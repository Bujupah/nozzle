// A headphone stand for a desk
$fn = 40;
hook = 58;
color("#1b4d3e") difference() {
  linear_extrude(height = 6) offset(r = 6) square([84, 72 - 12], center = true);
  for (x = [-28, 28]) translate([x, -22, -1]) cylinder(d = 4.5, h = 10);
}
color("#f3ead8") difference() {
  rotate([90, 0, 90]) translate([0, 0, -10]) linear_extrude(height = 20) polygon([
    [22, 5.9], [32, 5.9], [32, 132], [22 - hook, 132], [22 - hook, 116], [28 - hook, 116], [28 - hook, 124], [18, 124], [22, 118]
  ]);
  hull() for (x = [-4, 4]) translate([x, 40, 30]) rotate([90, 0, 0]) cylinder(d = 8, h = 30);
}
