// A desk sign that says HELLO, white letters on a blue base
$fn = 32;
letters = 30;
color("#3b6ef5") hull() for (x = [-62, 62], y = [-13, 13]) translate([x, y, 0]) cylinder(r1 = 6, r2 = 5, h = 8);
color("#fffdf6") translate([0, 4, 7.9]) rotate([90, 0, 0]) linear_extrude(height = 9)
  text("HELLO", size = letters, halign = "center", valign = "baseline", spacing = 1.05);
