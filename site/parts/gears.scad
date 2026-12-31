// Two gears that turn together on a base, one pink and one yellow
$fn = 48;
m = 3;
module gear(teeth, h, hole) {
  r = m * teeth / 2;
  difference() {
    linear_extrude(height = h) union() {
      circle(r = r - 1.2 * m);
      for (i = [0 : teeth - 1]) rotate(i * 360 / teeth)
        polygon([[r - 1.6 * m, -0.9 * m], [r - 0.2 * m, -0.72 * m], [r + 0.9 * m, -0.36 * m],
                 [r + 0.9 * m, 0.36 * m], [r - 0.2 * m, 0.72 * m], [r - 1.6 * m, 0.9 * m]]);
    }
    translate([0, 0, -1]) cylinder(d = hole, h = h + 2);
    for (i = [0 : 4]) rotate(i * 72 + 36) translate([r * 0.52, 0, -1]) cylinder(d = r * 0.42, h = h + 2, $fn = 32);
  }
}
color("#f472b6") translate([-32, 34, 0]) union() {
  gear(22, 8, 8.4);
  translate([26, 0, 7.9]) cylinder(d = 8, h = 14);
}
color("#facc15") translate([36, 26, 0]) gear(16, 8, 8.4);
color("#e5e7eb") translate([0, -34, 0]) union() {
  hull() {
    translate([-28.5, 0, 0]) cylinder(d = 36, h = 4);
    translate([28.5, 0, 0]) cylinder(d = 28, h = 4);
  }
  for (x = [-28.5, 28.5]) translate([x, 0, 3.9]) cylinder(d = 8, h = 10);
}
