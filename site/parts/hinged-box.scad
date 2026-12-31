// A teal box with an orange lid that opens on a hinge
$fn = 40;
w = 70; d = 46; h = 32; wall = 2.4;
module shell(height) {
  difference() {
    linear_extrude(height = height) offset(r = 5) square([w - 10, d - 10], center = true);
    translate([0, 0, wall]) linear_extrude(height = height) offset(r = 5 - wall) square([w - 10, d - 10], center = true);
  }
}
module knuckle(x, len, z) {
  translate([x, 0, z]) rotate([0, 90, 0]) difference() {
    cylinder(d = 7, h = len, center = true);
    cylinder(d = 2.4, h = len + 2, center = true);
  }
}
color("#14a89a") union() {
  shell(h);
  translate([0, d / 2 + 3.2, 0]) for (x = [-24, 0, 24]) difference() {
    union() {
      knuckle(x, 11, h - 3.5);
      translate([x, -2.2, h - 8.5]) cube([11, 4, 10], center = true);
    }
    translate([x, 0, h - 3.5]) rotate([0, 90, 0]) cylinder(d = 2.4, h = 20, center = true);
  }
}
color("#ff7a3d") translate([0, d + 16, 0]) union() {
  shell(12);
  translate([0, -d / 2 - 3.2, 0]) for (x = [-12, 12]) difference() {
    union() {
      knuckle(x, 11, 3.5);
      translate([x, 2.2, 3.5]) cube([11, 4, 7], center = true);
    }
    translate([x, 0, 3.5]) rotate([0, 90, 0]) cylinder(d = 2.4, h = 20, center = true);
  }
}
