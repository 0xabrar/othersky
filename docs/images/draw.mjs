// Draws the pictures in docs/images. Each one gets a light and a dark version.
//
//   node draw.mjs FONT_DIR OUT_DIR
//
// FONT_DIR has shantell-sans-latin-500-normal.woff2 from the npm package @fontsource/shantell-sans.
import fs from "node:fs";
import path from "node:path";
import rough from "roughjs";
import opentype from "opentype.js";
import wawoff2 from "wawoff2";

const [fontDir, outDir] = process.argv.slice(2);
const file = path.join(fontDir, "shantell-sans-latin-500-normal.woff2");
const ttf = Buffer.from(await wawoff2.decompress(fs.readFileSync(file)));
const font = opentype.parse(ttf.buffer.slice(ttf.byteOffset, ttf.byteOffset + ttf.length));

const THEMES = {
  light: {
    ink: "#1e1e1e", soft: "#6b7280",
    blue: ["#1971c2", "#a5d8ff"], green: ["#2f9e44", "#b2f2bb"], red: ["#e03131", "#ffc9c9"],
    yellow: ["#e67700", "#ffe08a"], violet: ["#6741d9", "#d0bfff"], gray: ["#6b7280", "#dee2e6"],
  },
  dark: {
    ink: "#e9ecef", soft: "#9aa4b2",
    blue: ["#74c0fc", "#1f4b70"], green: ["#69db7c", "#23572f"], red: ["#ff8787", "#6b2a2e"],
    yellow: ["#ffd43b", "#63501a"], violet: ["#b197fc", "#43367a"], gray: ["#9aa4b2", "#39414d"],
  },
};

const gen = rough.generator();
const num = (n) => Math.round(n * 10) / 10;

class Picture {
  constructor(width, height, theme) {
    Object.assign(this, { width, height, theme, parts: [], seed: 7 });
  }
  shape(drawable) {
    for (const p of gen.toPaths(drawable)) {
      const d = p.d.replace(/-?\d+\.\d+/g, (n) => num(+n));
      const dash = drawable.options.strokeLineDash && p.fill === "none" && p.stroke === drawable.options.stroke
        ? ` stroke-dasharray="${drawable.options.strokeLineDash.join(" ")}"` : "";
      this.parts.push(`<path d="${d}" fill="${p.fill || "none"}" stroke="${p.stroke}" stroke-width="${num(p.strokeWidth)}"${dash} stroke-linecap="round" stroke-linejoin="round"/>`);
    }
  }
  options(color, more = {}) {
    const [stroke, fill] = color === "ink" ? [this.theme.ink] : this.theme[color];
    return { seed: this.seed++, roughness: 1.3, bowing: 1.2, stroke, strokeWidth: 2.2, fill,
      fillStyle: "hachure", fillWeight: 1.6, hachureGap: 6, hachureAngle: -41, ...more };
  }
  glyphs(text, size) {
    let x = 0;
    const out = [];
    for (const ch of text) {
      if (!font.charToGlyphIndex(ch)) throw new Error(`no glyph for ${JSON.stringify(ch)}`);
      const glyph = font.charToGlyph(ch);
      out.push([glyph, font, x]);
      x += (glyph.advanceWidth / font.unitsPerEm) * size;
    }
    return { out, width: x };
  }
  /** `align` is where x is: start, middle or end. y is the middle of the first line. */
  text(x, y, text, { size = 24, color = "ink", align = "middle", gap = 1.25 } = {}) {
    const fill = Array.isArray(this.theme[color]) ? this.theme[color][0] : this.theme[color];
    text.split("\n").forEach((line, i) => {
      const { out, width } = this.glyphs(line, size);
      const left = x - { start: 0, middle: width / 2, end: width }[align];
      const base = y + i * size * gap + size * 0.34;
      const d = out.map(([g, , gx]) => g.getPath(left + gx, base, size).toPathData(1)).join("");
      this.parts.push(`<path d="${d}" fill="${fill}"/>`);
    });
  }
  box(x, y, w, h, text, color, { size = 24, dash, plain, r = 14, small } = {}) {
    const d = `M${x + r} ${y} L${x + w - r} ${y} Q${x + w} ${y} ${x + w} ${y + r} L${x + w} ${y + h - r} Q${x + w} ${y + h} ${x + w - r} ${y + h} L${x + r} ${y + h} Q${x} ${y + h} ${x} ${y + h - r} L${x} ${y + r} Q${x} ${y} ${x + r} ${y}`;
    const more = dash ? { strokeLineDash: [9, 8], fill: undefined } : plain ? { fill: undefined } : { fillStyle: "solid" };
    this.shape(gen.path(d, this.options(color, { roughness: 1, ...more })));
    const lines = text.split("\n");
    const total = (lines.length - 1) * size * 1.25 + (small ? size * 1.15 : 0);
    this.text(x + w / 2, y + h / 2 - total / 2, text, { size });
    if (small) this.text(x + w / 2, y + h / 2 + total / 2 + 2, small, { size: size * 0.75 });
  }
  can(x, y, w, h, text, color, { size = 26, small } = {}) {
    const e = 17;
    const o = this.options(color, { roughness: 0.9, fillStyle: "solid" });
    this.shape(gen.path(`M${x} ${y + e} C${x} ${y - e * 0.35} ${x + w} ${y - e * 0.35} ${x + w} ${y + e} L${x + w} ${y + h - e} C${x + w} ${y + h + e * 0.35} ${x} ${y + h + e * 0.35} ${x} ${y + h - e} Z`, o));
    this.shape(gen.path(`M${x} ${y + e} C${x} ${y + e * 2.3} ${x + w} ${y + e * 2.3} ${x + w} ${y + e}`, this.options(color, { roughness: 0.9, fill: undefined })));
    this.text(x + w / 2, y + h / 2 + (small ? -3 : 10), text, { size });
    if (small) this.text(x + w / 2, y + h / 2 + size * 1.05, small, { size: size * 0.72 });
  }
  /** A curve through the points, with a head at the end. */
  arrow(points, color = "ink", { dash } = {}) {
    const o = this.options(color, { roughness: 0.8, fill: undefined, strokeLineDash: dash ? [8, 8] : undefined });
    this.shape(points.length > 2 ? gen.curve(points, o) : gen.line(...points[0], ...points[1], o));
    const [a, b] = points.slice(-2);
    const angle = Math.atan2(b[1] - a[1], b[0] - a[0]);
    for (const side of [2.65, -2.65]) {
      this.shape(gen.line(...b, b[0] + 17 * Math.cos(angle + side), b[1] + 17 * Math.sin(angle + side), this.options(color, { roughness: 0.6, fill: undefined })));
    }
  }
  save(name) {
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 ${this.width} ${this.height}">${this.parts.join("")}</svg>\n`;
    fs.writeFileSync(path.join(outDir, name), svg);
  }
}

const pictures = {
  "layers": [844, 700, (p) => {
    p.box(14,12,816,83,"Interface","blue",{size:27,small:"Rune draws the sky, settings, notes and questions"});
    p.arrow([[298,104],[298,153]]);
    p.text(278,128,"Start, stop, mute",{size:20,align:"end"});
    p.arrow([[546,153],[546,104]]);
    p.text(566,128,"Status and replies",{size:20,align:"start"});
    p.box(14,163,816,84,"Session engine","violet",{size:27,small:"Coordinates the connection and runs actions in order"});
    for (const [i,name,detail,color] of [
      [0,"Link","WebRTC","blue"], [1,"Senses","Screen and audio","green"],
      [2,"Hands","Mouse and keys","yellow"], [3,"Ink","Notes and lines","red"]]) {
      const x=14+i*210;
      p.arrow([[x+93,257],[x+93,292]]);
      p.box(x,302,186,90,name,color,{size:24,small:detail});
    }
    p.arrow([[527,402],[527,439]]);
    p.text(506,420,"For a click",{size:19,align:"end"});
    p.box(14,450,816,76,"Shared input rules","yellow",{size:25,small:"Check the target and give your own mouse priority"});
    p.arrow([[422,535],[422,563]]);
    p.box(14,574,816,114,"","green");
    p.text(422,599,"Desktop adapters",{size:24});
    for (const [x,title,detail] of [[151,"XTEST","X11"],[422,"Desktop portal","GNOME, Plasma"],[690,"Virtual input","Sway, Hyprland, Niri"]]) {
      p.text(x,635,title,{size:21});
      p.text(x,665,detail,{size:18});
    }

  }],
  "session": [900, 566, (p) => {
    p.text(103,29,"You",{size:26});
    p.text(450,29,"othersky on Linux",{size:26});
    p.text(797,29,"Skydive",{size:26});
    p.box(12,65,182,78,"Start","yellow",{size:24,small:"Click the sky"});
    p.arrow([[203,104],[273,104]]);
    p.box(285,59,330,90,"1. Connect","violet",{size:24,small:"Use your ChatGPT sign-in"});
    p.arrow([[625,104],[694,104]]);
    p.box(706,65,182,78,"Ready","blue",{size:24});
    p.arrow([[450,159],[450,189]]);
    p.box(12,203,182,78,"Ask","yellow",{size:24,small:"Speak or type"});
    p.arrow([[203,242],[273,242]]);
    p.box(285,198,330,88,"2. Share","green",{size:24,small:"Screen, voice and text"});
    p.arrow([[625,242],[694,242]]);
    p.box(706,203,182,200,"Choose\nthe next\naction","blue",{size:23});
    p.arrow([[694,347],[625,347]]);
    p.arrow([[625,386],[694,386]]);
    p.text(661,411,"Result",{size:16});
    p.box(285,319,330,92,"3. Check and act","violet",{size:24,small:"Click, type or draw"});
    p.arrow([[275,365],[205,365]]);
    p.box(12,326,182,78,"Watch","yellow",{size:24,small:"Or step in"});
    p.arrow([[285,329],[245,303],[285,272]]);
    p.text(222,304,"Repeat",{size:18,align:"end"});
    p.box(12,467,182,78,"Stop","yellow",{size:24,small:"Click the square"});
    p.arrow([[203,506],[273,506]]);
    p.box(285,461,330,90,"4. Disconnect","red",{size:24,small:"Stop sharing and release keys"});
    p.arrow([[625,506],[694,506]]);
    p.box(706,467,182,78,"Session ends","gray",{size:22});
  }],
  "action": [876, 228, (p) => {
    p.box(12,14,200,88,"Skydive","blue",{size:24,small:"Requests a click"});
    p.arrow([[225,58],[288,58]]);
    p.box(300,14,214,88,"Allowed?","yellow",{size:24,small:"Check the target"});
    p.arrow([[526,58],[637,58]]);
    p.text(580,35,"Yes",{size:20});
    p.box(650,14,214,88,"Click","green",{size:24,small:"On your desktop"});
    p.arrow([[407,111],[407,150]]);
    p.text(440,129,"No",{size:19});
    p.arrow([[757,111],[757,150]]);
    p.box(12,161,852,54,"Report the result to Skydive","violet",{size:23});
  }],
  "test": [880, 202, (p) => {
    p.box(12,22,211,94,"Test script","yellow",{size:25,small:"Send a click"});
    p.arrow([[234,69],[302,69]]);
    p.box(315,22,226,94,"othersky","violet",{size:26,small:"Run the action"});
    p.arrow([[554,69],[620,69]]);
    p.box(633,22,235,94,"Test window","green",{size:25,small:"Record the click"});
    p.arrow([[749,127],[749,170],[627,170]]);
    p.arrow([[118,127],[118,170],[246,170]]);
    p.text(436,170,"Do the coordinates match?",{size:24});
  }],
  "connecting": [800, 124, (p) => {
    p.box(12, 14, 216, 96, "Sign in", "yellow", { size: 25, small: "with ChatGPT" });
    p.arrow([[240, 62], [288, 62]]);
    p.box(300, 14, 216, 96, "Request a session", "violet", { size: 21, small: "over HTTPS" });
    p.arrow([[528, 62], [576, 62]]);
    p.box(588, 14, 200, 96, "Connected", "green", { size: 25, small: "over WebRTC" });
  }],
  "connection": [800, 326, (p) => {
    p.box(12, 44, 160, 270, "othersky", "violet", { size: 27 });
    p.box(628, 44, 160, 270, "Skydive", "blue", { size: 27 });
    p.text(400, 20, "One WebRTC connection", { size: 23 });
    [
      ["Audio", "Opus", "yellow"],
      ["Your screen", "H.264 video, up to 10 fps", "green"],
      ["Actions and results", "Data channel", "red"],
    ].forEach(([what, how, color], i) => {
      const y = 94 + i * 88;
      p.arrow([[400, y], [616, y]], color);
      if (color !== "green") p.arrow([[400, y], [184, y]], color);
      else p.shape(gen.line(184, y, 402, y, p.options(color, { roughness: 0.8, fill: undefined })));
      p.text(400, y - 20, what, { size: 23 });
      p.text(400, y + 22, how, { size: 18, color: "soft" });
    });
  }],
};

for (const [name, [width, height, draw]] of Object.entries(pictures)) {
  for (const [theme, colors] of Object.entries(THEMES)) {
    const p = new Picture(width, height, colors);
    draw(p);
    p.save(`${name}-${theme}.svg`);
  }
}
