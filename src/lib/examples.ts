import deskSign from "@/assets/examples/desk-sign.png";
import drilledPlate from "@/assets/examples/drilled-plate.png";
import gears from "@/assets/examples/gears.png";
import hingedBox from "@/assets/examples/hinged-box.png";
import bracket from "@/assets/examples/l-bracket.png";
import liddedBox from "@/assets/examples/lidded-box.png";
import phoneStand from "@/assets/examples/phone-stand.png";
import planter from "@/assets/examples/planter.png";

export type Example = { name: string; prompt: string; picture: string };

/** Shapes the built-in rules know. */
export const RULE_EXAMPLES: Example[] = [
  {
    name: "Box with a lid",
    prompt: "60x40x30 open box with 2mm walls and a lid",
    picture: liddedBox,
  },
  { name: "Drilled plate", prompt: "80x50x4 plate with four M4 holes", picture: drilledPlate },
  { name: "Bracket", prompt: "L bracket 50x30x40 with 4 M4 holes", picture: bracket },
  { name: "Phone stand", prompt: "Phone stand 80mm wide", picture: phoneStand },
];

export const AGENT_EXAMPLES: Example[] = [
  {
    name: "Hinged box",
    prompt: "A teal box with an orange lid that opens on a hinge",
    picture: hingedBox,
  },
  {
    name: "Turning gears",
    prompt: "Two gears that turn together on a base, one pink and one yellow",
    picture: gears,
  },
  {
    name: "Desk sign",
    prompt: "A desk sign that says HELLO, white letters on a blue base",
    picture: deskSign,
  },
  {
    name: "Planter",
    prompt: "A purple fluted planter, 90 mm wide, with a yellow drip tray",
    picture: planter,
  },
];
