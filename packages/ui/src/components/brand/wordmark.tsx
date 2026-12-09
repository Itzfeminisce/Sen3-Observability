import { pressNudge, wipeReveal } from '../../lib/motion';

/**
 * The Sen3 wordmark: the word `sen3` set in Outfit 700 and converted to
 * outlines. There is no symbol, no monogram and no icon -- this single drawing
 * is the whole mark, generated from Outfit with fontTools.
 *
 * Two rules come with it, and both are the reason this file exists at all:
 *
 * 1. **The word is never typed.** Typing it makes the mark depend on which font
 *    the browser resolved, at which weight, and on the network not failing. The
 *    SVG is placed instead, so it is the same drawing every time. The only place
 *    `rustrak` is written as text is inside a prose sentence, where it is a word
 *    and not the mark.
 * 2. **It never goes in a box.** No tile, no rounded square, no field behind it
 *    at UI sizes.
 *
 * ## Sizing, and why it always looks too big at first
 *
 * The artwork box is trimmed to the ink -- no ascender room, no descender room.
 * So an 18px wordmark has 18px letters, while 18px *text* beside it has letters
 * of about 13px. Matched by box height the mark always over-powers its
 * neighbours; it wants to be set against the surrounding **cap height**, which
 * in practice means going one step smaller than feels right. The sizes in use
 * are 18px in the header, 22px on brand panels, 26px on the About card.
 *
 * Brand floors: 20px in the product header, 24-32px in docs, 14px absolute.
 * Below 14px the word stops being readable and the answer is the square poster
 * asset, not a smaller wordmark -- which is why a 1:1 slot (favicon, avatar, app
 * icon) does not use this component.
 *
 * ## Clear space belongs to the layout, not to the mark
 *
 * The brand asks for half an x-height on all four sides. That used to live in a
 * `RustrakWordmarkLockup` wrapper which applied it as padding -- and it was
 * wrong, because every call site puts the mark inside a link. Padding on a
 * wrapper inside the link is clickable but is not the `group`, so the ring
 * around the artwork took clicks while doing nothing on hover: a dead border you
 * could press.
 *
 * So the clear space is the container's job. Every surface that carries the mark
 * already gives it far more than the ratio asks for (`px-4` in the header,
 * `p-12` on the brand panels), and the interactive element now measures exactly
 * the artwork, so what you can click and what reacts are the same rectangle.
 *
 * ## Hover and press
 *
 * Both are borrowed from `Button` rather than designed here, so the mark answers
 * the pointer in the same language as every control around it:
 *
 * | | `Button` | here |
 * |---|---|---|
 * | Hover | colour only, no movement | lime wipes in, no movement |
 * | Press | `active:translate-y-px`, 1px down | the same, 1px down |
 * | Timing | bare `transition-all`: 150ms, `cubic-bezier(.4,0,.2,1)` | the same defaults |
 *
 * The wipe runs left to right with a hard leading edge, so the mark reads as
 * being converted rather than recoloured.
 *
 * An earlier version of this ran a bespoke pair of asymmetric curves -- 190ms
 * decelerating in, 130ms accelerating out -- which is textbook micro-interaction
 * practice and was still wrong here. Consistency of timing and easing across a
 * UI matters as much as consistency of colour, and a mark keeping private time
 * next to controls that all share one clock reads as a foreign element no matter
 * how well tuned it is on its own.
 *
 * The wipe is a CSS `clip-path` inset rather than an SVG `<clipPath>`, which
 * needs a unique id per instance and therefore a hook and a client boundary.
 * With the inset there is nothing to name, so this stays a server component with
 * no runtime attached.
 */

const LETTERS = [
  // s
  'M230.50 12.50Q187.50 12.50 146.00 1.25Q104.50 -10.00 69.25 -30.25Q34.00 -50.50 9.00 -78.00L95.50 -166.00Q120.00 -139.50 153.00 -125.25Q186.00 -111.00 225.00 -111.00Q252.00 -111.00 266.25 -118.75Q280.50 -126.50 280.50 -141.00Q280.50 -159.00 263.25 -168.50Q246.00 -178.00 219.00 -185.25Q192.00 -192.50 162.00 -201.75Q132.00 -211.00 104.75 -227.00Q77.50 -243.00 60.50 -271.25Q43.50 -299.50 43.50 -344.00Q43.50 -390.50 67.50 -425.25Q91.50 -460.00 135.50 -479.75Q179.50 -499.50 239.00 -499.50Q300.50 -499.50 353.25 -478.25Q406.00 -457.00 439.00 -414.50L352.00 -326.50Q329.00 -353.50 300.50 -364.75Q272.00 -376.00 244.50 -376.00Q218.50 -376.00 205.75 -368.25Q193.00 -360.50 193.00 -347.00Q193.00 -331.50 210.00 -322.50Q227.00 -313.50 254.00 -306.50Q281.00 -299.50 310.75 -289.75Q340.50 -280.00 367.50 -262.75Q394.50 -245.50 411.50 -217.00Q428.50 -188.50 428.50 -143.00Q428.50 -71.50 375.00 -29.50Q321.50 12.50 230.50 12.50Z',
  // e
  'M751.50 11.00Q672.50 11.00 611.25 -21.50Q550.00 -54.00 515.00 -111.75Q480.00 -169.50 480.00 -243.00Q480.00 -316.00 514.25 -373.25Q548.50 -430.50 607.75 -463.75Q667.00 -497.00 740.50 -497.00Q812.50 -497.00 867.75 -465.75Q923.00 -434.50 954.50 -379.50Q986.00 -324.50 986.00 -254.00Q986.00 -240.50 984.50 -226.00Q983.00 -211.50 979.00 -193.00L560.00 -191.50V-296.50L914.00 -298.00L848.00 -253.50Q847.00 -295.50 834.75 -323.25Q822.50 -351.00 799.25 -365.50Q776.00 -380.00 741.50 -380.00Q705.50 -380.00 679.00 -363.50Q652.50 -347.00 638.25 -316.75Q624.00 -286.50 624.00 -244.00Q624.00 -201.00 639.25 -170.25Q654.50 -139.50 683.00 -123.25Q711.50 -107.00 751.00 -107.00Q787.00 -107.00 816.00 -119.25Q845.00 -131.50 867.00 -156.50L951.00 -72.50Q915.00 -31.00 864.00 -10.00Q813.00 11.00 751.50 11.00Z',
  // n
  'M1381.00 0.00V-276.50Q1381.00 -315.00 1357.50 -338.25Q1334.00 -361.50 1297.62 -361.50Q1272.87 -361.50 1253.69 -351.00Q1234.50 -340.50 1223.75 -321.25Q1213.00 -302.00 1213.00 -276.50L1153.50 -305.50Q1153.50 -363.00 1178.75 -405.75Q1204.00 -448.50 1248.45 -472.25Q1292.90 -496.00 1349.20 -496.00Q1402.50 -496.00 1444.25 -470.50Q1486.00 -445.00 1510.00 -403.00Q1534.00 -361.00 1534.00 -311.00V0.00ZM1060.00 0.00V-486.00H1213.00V0.00Z',
  // 3
  'M1830.50 11.00Q1757.50 11.00 1696.50 -14.50Q1635.50 -40.00 1593.50 -88.00L1695.00 -188.50Q1714.00 -160.50 1750.50 -143.25Q1787.00 -126.00 1828.00 -126.00Q1864.50 -126.00 1891.75 -139.00Q1919.00 -152.00 1934.50 -176.00Q1950.00 -200.00 1950.00 -232.50Q1950.00 -266.00 1934.25 -289.50Q1918.50 -313.00 1889.25 -325.75Q1860.00 -338.50 1819.00 -338.50Q1800.00 -338.50 1779.25 -336.00Q1758.50 -333.50 1745.00 -328.50L1814.00 -415.50Q1842.00 -423.50 1867.50 -429.00Q1893.00 -434.50 1914.50 -434.50Q1968.50 -434.50 2011.75 -409.00Q2055.00 -383.50 2080.25 -337.00Q2105.50 -290.50 2105.50 -227.00Q2105.50 -156.50 2071.25 -102.75Q2037.00 -49.00 1975.25 -19.00Q1913.50 11.00 1830.50 11.00ZM1745.00 -328.50V-416.00L1917.00 -617.50L2092.50 -618.50L1914.00 -415.00ZM1637.50 -572.50V-706.00H2092.50V-618.50L1969.50 -572.50Z',
];

export function Wordmark({
  className,
  still,
}: {
  className?: string;
  /**
   * Drop the hover entirely. For surfaces that are already lime, where filling
   * the mark with lime fills it with nothing.
   */
  still?: boolean;
}) {
  return (
    <svg
      className={still ? className : `group ${pressNudge} ${className ?? ''}`}
      width="2097"
      height="738.5"
      viewBox="9 -726 2097 738.5"
      xmlns="http://www.w3.org/2000/svg"
      role="img"
      aria-label="Sen3"
    >
      {LETTERS.map((d) => (
        <path key={d} d={d} className="fill-current" />
      ))}
      {!still && (
        <g className={`fill-fg-brand ${wipeReveal}`}>
          {LETTERS.map((d) => (
            <path key={d} d={d} />
          ))}
        </g>
      )}
    </svg>
  );
}

Wordmark.displayName = 'Wordmark';
