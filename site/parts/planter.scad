// A purple fluted planter, 90 mm wide, with a yellow drip tray
$fn = 72;
flutes = 18;
module fluted(r, h, bump) {
  linear_extrude(height = h, twist = 20, slices = 14, scale = 1.12)
    union() {
      circle(r = r);
      for (i = [0 : flutes - 1]) rotate(i * 360 / flutes) translate([r, 0]) circle(r = bump, $fn = 12);
    }
}
color("#8b5cf6") difference() {
  fluted(36, 78, 4);
  translate([0, 0, 3]) cylinder(r1 = 33, r2 = 38, h = 90);
  for (i = [0 : 2]) rotate(i * 120) translate([14, 0, -1]) cylinder(d = 7, h = 10, $fn = 24);
}
color("#facc15") translate([98, 0, 0]) difference() {
  cylinder(r1 = 45, r2 = 49, h = 12);
  translate([0, 0, 2.4]) cylinder(r1 = 42.4, r2 = 47, h = 12);
}
