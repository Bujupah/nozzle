use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use manifold_rust::cancel::CancelToken;
use manifold_rust::linalg::Mat3x4;
use manifold_rust::manifold::Manifold;

use super::shapes::{self, Bench, Geo};
use super::syntax::{Arg, Expr, Function, Item, Module, Op, ParamDef, Stmt};
use super::value::{binary, call, negate, Value};
use super::{CadError, Scene};
use crate::color::{Color, Palette};
use crate::customize::words;
use crate::threemf::{compose, IDENTITY};

const MAX_CALLS: usize = 1500;
const MAX_STEPS: u64 = 20_000_000;

type Vars = HashMap<String, Value>;

/// Names visible in one block. Definitions are found wherever they appear in the
/// block, as in OpenSCAD.
struct Scope<'a> {
    vars: RefCell<Vars>,
    modules: HashMap<&'a str, &'a Module>,
    functions: HashMap<&'a str, &'a Function>,
    parent: Option<Rc<Scope<'a>>>,
}

struct Children<'a> {
    stmts: &'a [Stmt],
    ctx: Ctx<'a>,
}

#[derive(Clone)]
struct Ctx<'a> {
    scope: Rc<Scope<'a>>,
    /// Variables starting with `$` follow the call chain, not the source layout.
    specials: Rc<Vars>,
    children: Option<Rc<Children<'a>>>,
}

pub struct Args {
    pub positional: Vec<Value>,
    pub named: Vec<(String, Value)>,
}

impl Args {
    pub fn named(&self, name: &str) -> Option<&Value> {
        self.named.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v)
    }

    /// A parameter given by name, or else by position.
    pub fn get(&self, name: &str, index: usize) -> Option<&Value> {
        self.named(name).or_else(|| self.positional.get(index))
    }

    pub fn num(&self, name: &str, index: usize) -> Option<f64> {
        self.get(name, index).and_then(Value::num)
    }

    pub fn flag(&self, name: &str, index: usize) -> bool {
        self.get(name, index).is_some_and(Value::truthy)
    }
}

/// A part of an assembly, built where its own source puts it and then moved.
pub struct Piece {
    pub name: String,
    pub pose: Mat3x4,
    pub solid: Manifold,
}

/// Where the search for parts has come to.
#[derive(Clone, Copy)]
struct Place {
    pose: Mat3x4,
    color: Option<Color>,
    /// Look inside modules, for a source that wraps the whole assembly in one.
    unwrap: bool,
}

struct Machine<'l> {
    bench: Bench<'l>,
    /// Leave out what fails instead of giving up, for a source still being written.
    tolerant: bool,
    steps: Cell<u64>,
    calls: Cell<usize>,
}

/// Builds everything in the source as one shape.
pub fn run(stmts: &[Stmt], scene: &Scene, token: CancelToken) -> Result<(Geo, Palette), CadError> {
    let machine = Machine::new(scene, token);
    let parts = machine.block(stmts, &start(scene), Vars::new())?;
    let shape = shapes::union(parts, &machine.bench.token)?;
    Ok((shape, machine.bench.palette.into_inner()))
}

/// Builds the parts that the top level places, each on its own.
pub fn run_parts(
    stmts: &[Stmt],
    scene: &Scene,
    token: CancelToken,
) -> Result<(Vec<Piece>, Palette), CadError> {
    let machine = Machine::new(scene, token);
    let collect = |unwrap| {
        let mut out = Vec::new();
        let place = Place {
            pose: IDENTITY,
            color: None,
            unwrap,
        };
        machine.pieces(stmts, &start(scene), place, &mut out).map(|()| out)
    };
    let mut parts = collect(false)?;
    if parts.len() == 1 {
        let inner = collect(true)?;
        if inner.len() > 1 {
            parts = inner;
        }
    }
    Ok((parts, machine.bench.palette.into_inner()))
}

/// Builds whatever an unfinished source places so far.
pub fn run_unfinished(
    stmts: &[Stmt],
    scene: &Scene,
    token: CancelToken,
) -> Result<(Vec<Piece>, Palette), CadError> {
    let machine = Machine::new(scene, token);
    let mut parts = Vec::new();
    let place = Place {
        pose: IDENTITY,
        color: None,
        unwrap: false,
    };
    machine.pieces(stmts, &start(scene), place, &mut parts)?;
    Ok((parts, machine.bench.palette.into_inner()))
}

fn start<'a>(scene: &Scene) -> Ctx<'a> {
    Ctx {
        scope: Rc::new(Scope {
            vars: RefCell::default(),
            modules: HashMap::new(),
            functions: HashMap::new(),
            parent: None,
        }),
        specials: Rc::new(Vars::from([
            ("$fn".to_string(), Value::Num(0.0)),
            ("$fa".to_string(), Value::Num(6.0)),
            ("$fs".to_string(), Value::Num(0.5)),
            ("$t".to_string(), Value::Num(scene.time)),
            ("$assembled".to_string(), Value::Bool(scene.assembled)),
            ("$preview".to_string(), Value::Bool(false)),
        ])),
        children: None,
    }
}

impl<'l> Machine<'l> {
    fn new(scene: &Scene<'l>, token: CancelToken) -> Self {
        Self {
            bench: Bench {
                token,
                library: scene.library,
                palette: RefCell::default(),
            },
            tolerant: scene.unfinished,
            steps: Cell::new(0),
            calls: Cell::new(0),
        }
    }

    fn forgive(&self, result: Result<(), CadError>) -> Result<(), CadError> {
        match result {
            Err(CadError::Stopped) => Err(CadError::Stopped),
            Err(_) if self.tolerant => Ok(()),
            result => result,
        }
    }

    fn step(&self) -> Result<(), CadError> {
        let steps = self.steps.get() + 1;
        self.steps.set(steps);
        if steps > MAX_STEPS {
            return Err(CadError::eval("this takes too many steps to work out"));
        }
        if steps % 256 == 0 && self.bench.token.is_cancelled() {
            return Err(CadError::Stopped);
        }
        Ok(())
    }

    fn call_depth<T>(&self, run: impl FnOnce() -> Result<T, CadError>) -> Result<T, CadError> {
        if self.calls.get() >= MAX_CALLS {
            return Err(CadError::eval("this calls itself too many times"));
        }
        self.calls.set(self.calls.get() + 1);
        let out = run();
        self.calls.set(self.calls.get() - 1);
        out
    }

    /// Runs statements in a scope of their own and returns the shapes they make.
    fn block<'a>(
        &self,
        stmts: &'a [Stmt],
        outer: &Ctx<'a>,
        vars: Vars,
    ) -> Result<Vec<Geo>, CadError> {
        let ctx = self.enter(stmts, outer, vars)?;
        let mut out = Vec::new();
        for stmt in stmts {
            self.statement(stmt, &ctx, &mut out)?;
        }
        Ok(out)
    }

    fn enter<'a>(
        &self,
        stmts: &'a [Stmt],
        outer: &Ctx<'a>,
        vars: Vars,
    ) -> Result<Ctx<'a>, CadError> {
        let mut modules = HashMap::new();
        let mut functions = HashMap::new();
        // The last assignment to a name wins everywhere in the block.
        let mut assigns: Vec<(&str, &Expr, usize)> = Vec::new();
        for stmt in stmts {
            match stmt {
                Stmt::Module(name, module) => {
                    modules.insert(name.as_str(), module);
                }
                Stmt::Function(name, function) => {
                    functions.insert(name.as_str(), function);
                }
                Stmt::Assign {
                    name, value, line, ..
                } => match assigns.iter_mut().find(|(n, ..)| n == name) {
                    Some(slot) => *slot = (name, value, *line),
                    None => assigns.push((name, value, *line)),
                },
                Stmt::Call { .. } | Stmt::If { .. } | Stmt::Block(_) => {}
            }
        }
        let mut ctx = Ctx {
            scope: Rc::new(Scope {
                vars: RefCell::new(vars),
                modules,
                functions,
                parent: Some(outer.scope.clone()),
            }),
            ..outer.clone()
        };
        for (name, value, line) in assigns {
            let bound = self.expr(value, &ctx).map(|value| self.bind(name, value, &mut ctx));
            self.forgive(bound.map_err(|e| e.at(line)))?;
        }
        Ok(ctx)
    }

    fn bind(&self, name: &str, value: Value, ctx: &mut Ctx<'_>) {
        if name.starts_with('$') {
            Rc::make_mut(&mut ctx.specials).insert(name.to_string(), value);
        } else {
            ctx.scope.vars.borrow_mut().insert(name.to_string(), value);
        }
    }

    fn statement<'a>(
        &self,
        stmt: &'a Stmt,
        ctx: &Ctx<'a>,
        out: &mut Vec<Geo>,
    ) -> Result<(), CadError> {
        self.forgive(self.run_statement(stmt, ctx, out))
    }

    fn run_statement<'a>(
        &self,
        stmt: &'a Stmt,
        ctx: &Ctx<'a>,
        out: &mut Vec<Geo>,
    ) -> Result<(), CadError> {
        self.step()?;
        match stmt {
            Stmt::Assign { .. } | Stmt::Module(..) | Stmt::Function(..) => Ok(()),
            Stmt::Block(stmts) => {
                out.extend(self.block(stmts, ctx, Vars::new())?);
                Ok(())
            }
            Stmt::If {
                test,
                yes,
                no,
                line,
            } => {
                let branch = if self.expr(test, ctx).map_err(|e| e.at(*line))?.truthy() {
                    yes
                } else {
                    no
                };
                out.extend(self.block(branch, ctx, Vars::new())?);
                Ok(())
            }
            Stmt::Call {
                name,
                args,
                children,
                line,
            } => self.call(name, args, children, ctx, out).map_err(|e| e.at(*line)),
        }
    }

    fn call<'a>(
        &self,
        name: &str,
        args: &'a [Arg],
        children: &'a [Stmt],
        ctx: &Ctx<'a>,
        out: &mut Vec<Geo>,
    ) -> Result<(), CadError> {
        if let Some((module, home)) = find(&ctx.scope, |s| s.modules.get(name).copied()) {
            let (vars, inner) = self.module_scope(module, home, args, children, ctx)?;
            let parts = self.call_depth(|| self.block(&module.body, &inner, vars))?;
            out.push(shapes::union(parts, &self.bench.token)?);
            return Ok(());
        }
        match name {
            "for" => self.each(args, ctx, &mut |ctx| {
                out.extend(self.block(children, ctx, Vars::new())?);
                Ok(())
            }),
            "intersection_for" => {
                let mut parts = Vec::new();
                self.each(args, ctx, &mut |ctx| {
                    let part = self.block(children, ctx, Vars::new())?;
                    parts.push(shapes::union(part, &self.bench.token)?);
                    Ok(())
                })?;
                out.push(shapes::intersection(parts, &self.bench.token)?);
                Ok(())
            }
            "let" | "assign" => {
                let inner = self.assign(args, ctx)?;
                out.extend(self.block(children, &inner, Vars::new())?);
                Ok(())
            }
            "children" => {
                let given = self.args(args, ctx)?;
                self.children(given.positional.first(), ctx, out)
            }
            "echo" => Ok(()),
            "assert" => {
                let given = self.args(args, ctx)?;
                if given.get("condition", 0).is_some_and(Value::truthy) {
                    out.extend(self.block(children, ctx, Vars::new())?);
                    return Ok(());
                }
                let why = given.get("message", 1).map(Value::to_string).unwrap_or_default();
                Err(CadError::eval(format!("an assert failed: {why}")))
            }
            _ => {
                let given = self.args(args, ctx)?;
                let mut ctx = ctx.clone();
                for (name, value) in given.named.iter().filter(|(n, _)| n.starts_with('$')) {
                    self.bind(name, value.clone(), &mut ctx);
                }
                let special = |name: &str| ctx.specials.get(name).and_then(Value::num);
                let detail = shapes::Detail {
                    count: special("$fn").unwrap_or(0.0),
                    angle: special("$fa").unwrap_or(6.0),
                    size: special("$fs").unwrap_or(0.5),
                };
                // Booleans treat each child separately, so `for` results stay apart here.
                let parts = self.child_parts(children, &ctx)?;
                if let Some(shape) = shapes::build(name, &given, detail, parts, &self.bench)? {
                    out.push(shape);
                }
                Ok(())
            }
        }
    }

    /// The arguments and surroundings a module of the source runs with.
    fn module_scope<'a>(
        &self,
        module: &'a Module,
        home: Rc<Scope<'a>>,
        args: &'a [Arg],
        children: &'a [Stmt],
        ctx: &Ctx<'a>,
    ) -> Result<(Vars, Ctx<'a>), CadError> {
        let given = self.args(args, ctx)?;
        let home = Ctx {
            scope: home,
            specials: ctx.specials.clone(),
            children: Some(Rc::new(Children {
                stmts: children,
                ctx: ctx.clone(),
            })),
        };
        let (vars, mut inner) = self.params(&module.params, given, &home)?;
        let count = children.iter().filter(|s| makes_shape(s)).count();
        Rc::make_mut(&mut inner.specials).insert("$children".into(), Value::Num(count as f64));
        Ok((vars, inner))
    }

    fn pieces<'a>(
        &self,
        stmts: &'a [Stmt],
        outer: &Ctx<'a>,
        place: Place,
        out: &mut Vec<Piece>,
    ) -> Result<(), CadError> {
        let ctx = self.enter(stmts, outer, Vars::new())?;
        stmts.iter().try_for_each(|stmt| self.piece(stmt, &ctx, place, out))
    }

    /// Follows loops, choices and movements down to the parts they place.
    fn piece<'a>(
        &self,
        stmt: &'a Stmt,
        ctx: &Ctx<'a>,
        place: Place,
        out: &mut Vec<Piece>,
    ) -> Result<(), CadError> {
        self.forgive(self.find_piece(stmt, ctx, place, out))
    }

    fn find_piece<'a>(
        &self,
        stmt: &'a Stmt,
        ctx: &Ctx<'a>,
        place: Place,
        out: &mut Vec<Piece>,
    ) -> Result<(), CadError> {
        self.step()?;
        let (name, args, children, line) = match stmt {
            Stmt::Assign { .. } | Stmt::Module(..) | Stmt::Function(..) => return Ok(()),
            Stmt::Block(stmts) => return self.pieces(stmts, ctx, place, out),
            Stmt::If {
                test,
                yes,
                no,
                line,
            } => {
                let yes_now = self.expr(test, ctx).map_err(|e| e.at(*line))?.truthy();
                return self.pieces(if yes_now { yes } else { no }, ctx, place, out);
            }
            Stmt::Call {
                name,
                args,
                children,
                line,
            } => (name.as_str(), args, children, *line),
        };
        let own = find(&ctx.scope, |s| s.modules.get(name).copied());
        let followed = match (name, own) {
            (_, Some((module, home))) if place.unwrap => {
                let place = Place {
                    unwrap: false,
                    ..place
                };
                let (vars, inner) = self
                    .module_scope(module, home, args, children, ctx)
                    .map_err(|e| e.at(line))?;
                let inner = self.enter(&module.body, &inner, vars)?;
                return module.body.iter().try_for_each(|s| self.piece(s, &inner, place, out));
            }
            (_, Some(_)) => None,
            ("for", None) => {
                return self
                    .each(args, ctx, &mut |ctx| self.pieces(children, ctx, place, out))
                    .map_err(|e| e.at(line))
            }
            ("let" | "assign", None) => {
                let inner = self.assign(args, ctx).map_err(|e| e.at(line))?;
                return self.pieces(children, &inner, place, out);
            }
            ("translate" | "rotate", None) => {
                let given = self.args(args, ctx).map_err(|e| e.at(line))?;
                shapes::movement(name, &given).map_err(|e| e.at(line))?.map(|step| Place {
                    pose: compose(&place.pose, &step),
                    ..place
                })
            }
            ("color", None) => {
                let given = self.args(args, ctx).map_err(|e| e.at(line))?;
                let color = shapes::paint(&given).map_err(|e| e.at(line))?;
                Some(Place {
                    color: place.color.or(color),
                    ..place
                })
            }
            _ => None,
        };
        if let Some(place) = followed {
            return self.pieces(children, ctx, place, out);
        }
        let mut made = Vec::new();
        self.statement(stmt, ctx, &mut made)?;
        match shapes::union(made, &self.bench.token)? {
            Geo::Empty => Ok(()),
            Geo::Flat(_) => Err(CadError::eval("this part is flat; use linear_extrude").at(line)),
            Geo::Solid(solid) if solid.is_empty() => Ok(()),
            Geo::Solid(solid) => {
                out.push(Piece {
                    name: part_name(stmt, ctx).unwrap_or_else(|| "Part".into()),
                    pose: place.pose,
                    solid: match place.color {
                        Some(color) => self.bench.paint(&solid, color),
                        None => solid,
                    },
                });
                Ok(())
            }
        }
    }

    /// One shape per child statement, so `difference` knows what to cut from.
    fn child_parts<'a>(
        &self,
        children: &'a [Stmt],
        ctx: &Ctx<'a>,
    ) -> Result<Vec<Geo>, CadError> {
        let inner = self.enter(children, ctx, Vars::new())?;
        let mut parts = Vec::new();
        for stmt in children.iter().filter(|s| makes_shape(s)) {
            let mut made = Vec::new();
            self.statement(stmt, &inner, &mut made)?;
            parts.push(shapes::union(made, &self.bench.token)?);
        }
        Ok(parts)
    }

    fn children<'a>(
        &self,
        which: Option<&Value>,
        ctx: &Ctx<'a>,
        out: &mut Vec<Geo>,
    ) -> Result<(), CadError> {
        let Some(children) = ctx.children.clone() else {
            return Ok(());
        };
        let wanted = match which {
            None => None,
            Some(value) => Some(
                value
                    .items()
                    .map_err(CadError::eval)?
                    .iter()
                    .filter_map(Value::num)
                    .collect::<Vec<_>>(),
            ),
        };
        // `$` variables set by the module reach the children it places.
        let mut home = children.ctx.clone();
        home.specials = ctx.specials.clone();
        let inner = self.enter(children.stmts, &home, Vars::new())?;
        let shapes = children.stmts.iter().filter(|s| makes_shape(s));
        for (i, stmt) in shapes.enumerate() {
            if wanted.as_ref().is_none_or(|w| w.contains(&(i as f64))) {
                self.call_depth(|| self.statement(stmt, &inner, out))?;
            }
        }
        Ok(())
    }

    /// Runs `body` for every combination of the loop variables.
    fn each<'a>(
        &self,
        loops: &'a [Arg],
        ctx: &Ctx<'a>,
        body: &mut dyn FnMut(&Ctx<'a>) -> Result<(), CadError>,
    ) -> Result<(), CadError> {
        let Some((first, rest)) = loops.split_first() else {
            return body(ctx);
        };
        let name = first
            .name
            .as_deref()
            .ok_or_else(|| CadError::eval("a loop needs a variable, as in for (i = [0:3])"))?;
        for value in self.expr(&first.value, ctx)?.items().map_err(CadError::eval)? {
            self.step()?;
            let mut inner = self.nest(ctx);
            self.bind(name, value, &mut inner);
            self.each(rest, &inner, body)?;
        }
        Ok(())
    }

    fn assign<'a>(&self, args: &'a [Arg], ctx: &Ctx<'a>) -> Result<Ctx<'a>, CadError> {
        let mut inner = self.nest(ctx);
        for arg in args {
            let value = self.expr(&arg.value, &inner)?;
            if let Some(name) = &arg.name {
                // A fresh scope each time, so `let (a = a + 1)` can read the outer `a`.
                inner = self.nest(&inner);
                self.bind(name, value, &mut inner);
            }
        }
        Ok(inner)
    }

    fn nest<'a>(&self, ctx: &Ctx<'a>) -> Ctx<'a> {
        Ctx {
            scope: Rc::new(Scope {
                vars: RefCell::default(),
                modules: HashMap::new(),
                functions: HashMap::new(),
                parent: Some(ctx.scope.clone()),
            }),
            ..ctx.clone()
        }
    }

    fn args<'a>(&self, args: &'a [Arg], ctx: &Ctx<'a>) -> Result<Args, CadError> {
        let mut out = Args {
            positional: Vec::new(),
            named: Vec::new(),
        };
        for arg in args {
            let value = self.expr(&arg.value, ctx)?;
            match &arg.name {
                Some(name) => out.named.push((name.clone(), value)),
                None => out.positional.push(value),
            }
        }
        Ok(out)
    }

    /// Matches arguments to parameters. Defaults see the place of definition.
    fn params<'a>(
        &self,
        params: &'a [ParamDef],
        given: Args,
        home: &Ctx<'a>,
    ) -> Result<(Vars, Ctx<'a>), CadError> {
        let mut ctx = home.clone();
        let mut vars = Vars::new();
        let mut positional = given.positional.into_iter();
        for param in params {
            let value = match given.named.iter().rev().find(|(n, _)| *n == param.name) {
                Some((_, value)) => Some(value.clone()),
                None => positional.next(),
            };
            let value = match (value, &param.default) {
                (Some(value), _) => value,
                (None, Some(default)) => self.expr(default, home)?,
                (None, None) => Value::Undef,
            };
            if param.name.starts_with('$') {
                self.bind(&param.name, value, &mut ctx);
            } else {
                vars.insert(param.name.clone(), value);
            }
        }
        for (name, value) in given.named.into_iter().filter(|(n, _)| n.starts_with('$')) {
            self.bind(&name, value, &mut ctx);
        }
        Ok((vars, ctx))
    }

    fn variable(&self, name: &str, ctx: &Ctx<'_>) -> Option<Value> {
        if name.starts_with('$') {
            return Some(ctx.specials.get(name).cloned().unwrap_or(Value::Undef));
        }
        let mut scope = Some(&ctx.scope);
        while let Some(at) = scope {
            if let Some(value) = at.vars.borrow().get(name) {
                return Some(value.clone());
            }
            scope = at.parent.as_ref();
        }
        None
    }

    fn expr<'a>(&self, expr: &'a Expr, ctx: &Ctx<'a>) -> Result<Value, CadError> {
        self.step()?;
        Ok(match expr {
            Expr::Undef => Value::Undef,
            Expr::Bool(b) => Value::Bool(*b),
            Expr::Num(n) => Value::Num(*n),
            Expr::Str(s) => Value::text(s),
            Expr::Var(name) => self
                .variable(name, ctx)
                .ok_or_else(|| CadError::eval(format!("there is no variable called “{name}”")))?,
            Expr::List(items) => {
                let mut out = Vec::new();
                for item in items {
                    self.item(item, ctx, &mut out)?;
                }
                Value::list(out)
            }
            Expr::Range(start, step, end) => {
                let need = |value: Value| {
                    value.num().ok_or_else(|| CadError::eval("a range needs plain numbers"))
                };
                let start = need(self.expr(start, ctx)?)?;
                let step = match step {
                    Some(step) => need(self.expr(step, ctx)?)?,
                    None => 1.0,
                };
                Value::Range(start, step, need(self.expr(end, ctx)?)?)
            }
            Expr::Not(inner) => Value::Bool(!self.expr(inner, ctx)?.truthy()),
            Expr::Neg(inner) => negate(&self.expr(inner, ctx)?),
            Expr::Binary(op, a, b) => {
                let a = self.expr(a, ctx)?;
                match (op, a.truthy()) {
                    (Op::And, false) => Value::Bool(false),
                    (Op::Or, true) => Value::Bool(true),
                    _ => binary(*op, &a, &self.expr(b, ctx)?),
                }
            }
            Expr::Choose(test, yes, no) => {
                let branch = if self.expr(test, ctx)?.truthy() { yes } else { no };
                self.expr(branch, ctx)?
            }
            Expr::Index(list, at) => self.expr(list, ctx)?.index(&self.expr(at, ctx)?),
            Expr::Member(list, name) => {
                let at = match name.as_str() {
                    "x" => 0.0,
                    "y" => 1.0,
                    "z" => 2.0,
                    other => return Err(CadError::eval(format!("“.{other}” does not exist"))),
                };
                self.expr(list, ctx)?.index(&Value::Num(at))
            }
            Expr::Let(assigns, body) => self.expr(body, &self.assign(assigns, ctx)?)?,
            Expr::Call(name, args) => self.function(name, args, ctx)?,
        })
    }

    fn function<'a>(
        &self,
        name: &str,
        args: &'a [Arg],
        ctx: &Ctx<'a>,
    ) -> Result<Value, CadError> {
        if let Some((function, home)) = find(&ctx.scope, |s| s.functions.get(name).copied()) {
            let given = self.args(args, ctx)?;
            let home = Ctx {
                scope: home,
                ..ctx.clone()
            };
            let (vars, inner) = self.params(&function.params, given, &home)?;
            let inner = self.nest(&inner);
            inner.scope.vars.replace(vars);
            return self.call_depth(|| self.expr(&function.body, &inner));
        }
        if name == "is_undef" {
            if let [Arg {
                value: Expr::Var(name),
                ..
            }] = args
            {
                let found = self.variable(name, ctx).unwrap_or(Value::Undef);
                return Ok(Value::Bool(found == Value::Undef));
            }
        }
        let given = self.args(args, ctx)?;
        call(name, &given.positional)
            .ok_or_else(|| CadError::eval(format!("there is no function called “{name}”")))
    }

    fn item<'a>(
        &self,
        item: &'a Item,
        ctx: &Ctx<'a>,
        out: &mut Vec<Value>,
    ) -> Result<(), CadError> {
        match item {
            Item::One(expr) => out.push(self.expr(expr, ctx)?),
            Item::Each(inner) => {
                let mut lists = Vec::new();
                self.item(inner, ctx, &mut lists)?;
                for list in lists {
                    out.extend(list.items().map_err(CadError::eval)?);
                }
            }
            Item::For(loops, inner) => {
                self.each(loops, ctx, &mut |ctx| self.item(inner, ctx, out))?;
            }
            Item::If(test, yes, no) => {
                if self.expr(test, ctx)?.truthy() {
                    self.item(yes, ctx, out)?;
                } else if let Some(no) = no {
                    self.item(no, ctx, out)?;
                }
            }
            Item::Let(assigns, inner) => self.item(inner, &self.assign(assigns, ctx)?, out)?,
        }
        Ok(())
    }
}

/// A part is called after the module that makes it.
fn part_name(stmt: &Stmt, ctx: &Ctx) -> Option<String> {
    match stmt {
        Stmt::Call { name, children, .. } => {
            let inside = children.iter().find_map(|s| part_name(s, ctx));
            let own = find(&ctx.scope, |s| s.modules.get(name.as_str()).copied());
            inside.or_else(|| own.map(|_| words(name)))
        }
        Stmt::Block(stmts) => stmts.iter().find_map(|s| part_name(s, ctx)),
        Stmt::If { .. } | Stmt::Assign { .. } | Stmt::Module(..) | Stmt::Function(..) => None,
    }
}

fn makes_shape(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Call { name, .. } => name != "echo",
        Stmt::If { .. } | Stmt::Block(_) => true,
        Stmt::Assign { .. } | Stmt::Module(..) | Stmt::Function(..) => false,
    }
}

fn find<'a, T>(
    scope: &Rc<Scope<'a>>,
    get: impl Fn(&Scope<'a>) -> Option<T>,
) -> Option<(T, Rc<Scope<'a>>)> {
    let mut at = Some(scope);
    while let Some(scope) = at {
        if let Some(found) = get(scope) {
            return Some((found, scope.clone()));
        }
        at = scope.parent.as_ref();
    }
    None
}
