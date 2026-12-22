// The six pictures of the home page's pipeline, all of one job: a bolero for the reference toddler, 92 cm tall.
// Every outline is the project's own data, in millimetres (y down). The pieces are the edges of the drafted
// pattern (public/exhibits/alter/opening.json). The body is the front outline of the form fitted to that wearer's chart
// (public/exhibits/fit/), and the jacket is the front view of its sewn drape (public/exhibits/pose/sewn/35-35.json).

const back = "M0 10L160 10L165 -93.4C106 -93.4 125.4 -165.2 139.3 -213.8L58.6 -237C52.9 -217.3 26.4 -225 0 -225Z";
const front = "M5 10L100 10C140.5 2 145 -70.8 145 -169.7C119.9 -169.7 109.8 -208.5 99.4 -237L24.2 -209.6C40.9 -163.8 20.8 -93.4 0 -93.4Z";
const sleeve = "M-84.9 335C-29 330.7 29 330.7 84.9 335L103.4 91.8C76.3 89.7 50.9 0 12.8 0C-43 0 -73.3 89.5 -103.4 91.8Z";
const body = "M34 646L17 610L9 601L7 600L3 601L-1 602L-7 600L-11 603L-23 623L-32 642L-104 620L-107 595L-109 567L-107 522L-104 506L-90 451L-87 429L-87 393L-86 349L-96 320L-98 319L-99 320L-109 341L-134 377L-151 399L-173 425L-203 468L-239 509L-267 550L-273 577L-273 589L-272 604L-273 609L-278 612L-283 609L-285 603L-287 587L-289 585L-301 603L-302 612L-306 624L-310 640L-316 645L-321 645L-322 643L-322 632L-320 612L-314 587L-300 549L-287 523L-226 427L-197 390L-151 324L-144 313L-134 287L-128 276L-123 270L-113 260L-96 249L-49 238L-43 233L-39 229L-38 225L-38 222L-49 205L-57 185L-59 183L-67 183L-71 177L-75 165L-77 149L-75 145L-68 144L-66 142L-63 106L-58 93L-51 83L-41 73L-29 67L-17 63L-2 61L14 62L27 65L40 72L49 81L59 93L64 106L66 142L69 144L75 144L78 148L78 153L75 164L71 176L67 183L60 183L58 185L51 203L38 222L38 226L39 229L43 233L49 238L97 249L114 261L123 269L129 276L134 286L143 308L153 325L197 390L228 430L286 519L300 548L315 587L320 612L322 633L321 645L317 645L310 640L306 619L303 613L302 603L290 585L288 587L285 603L283 609L279 612L274 609L272 604L274 589L274 578L268 550L239 509L203 468L174 425L151 399L135 377L109 340L100 321L98 319L97 320L88 342L86 351L88 395L88 430L90 449L104 504L107 523L110 566L108 594L104 620Z";
const tapes = [
  ["54", "M-87 376L-74 383L-59 385L-35 386L0 386L35 386L59 385L74 383L87 376", 380],
  ["53", "M-89 450L-79 456L-56 459L-34 461L0 461L34 461L56 459L79 456L90 450", 455],
  ["58", "M-107 523L-93 528L-65 530L-38 532L0 533L39 532L65 530L93 528L107 523", 528],
] as const;
const form = "M-5 21L11 21L23 25L32 30L41 37L50 49L55 60L57 70L58 97L60 100L64 100L66 101L67 104L68 108L65 121L61 132L57 137L51 136L49 138L46 150L40 161L40 167L40 171L44 174L72 177L100 184L103 186L105 205L106 208L112 212L122 223L133 237L143 253L158 280L166 291L172 305L179 315L185 327L194 340L200 352L210 367L227 398L232 409L239 421L260 459L260 462L256 465L256 467L267 488L278 519L282 543L283 561L282 574L278 575L276 573L272 565L270 552L265 550L264 549L262 531L259 524L255 519L251 536L246 538L243 538L241 536L240 533L241 520L241 509L236 487L234 482L233 480L231 480L214 490L211 489L168 423L160 410L155 398L142 386L135 376L108 333L100 338L96 344L102 371L100 385L99 401L97 404L98 428L102 451L102 454L90 464L86 469L82 470L9 471L-81 470L-85 469L-90 464L-101 455L-102 451L-97 428L-96 406L-99 402L-101 373L-101 358L-98 350L-97 342L-99 339L-107 334L-123 363L-138 388L-209 491L-211 492L-214 490L-231 481L-234 482L-236 487L-240 509L-240 520L-239 533L-241 536L-243 538L-246 538L-250 536L-253 519L-254 518L-259 525L-261 531L-263 549L-264 550L-269 552L-271 565L-275 573L-278 575L-281 574L-282 561L-281 543L-277 519L-266 488L-256 467L-256 466L-260 463L-260 460L-201 352L-192 340L-185 326L-164 294L-142 257L-135 245L-129 233L-121 222L-108 210L-105 192L-103 188L-101 186L-82 182L-42 176L-40 174L-39 168L-40 161L-45 150L-49 138L-51 136L-56 137L-57 137L-62 130L-64 123L-67 110L-67 105L-64 101L-59 100L-57 97L-56 70L-54 60L-48 47L-42 39L-31 30L-21 25L-12 22Z";
const jacket = [
  "M-45 176L-44 176L-43 177L-43 182L-39 192L-36 200L-30 210L-21 219L-9 224L-8 227L-15 262L-27 318L-33 349L-38 368L-42 379L-51 394L-61 401L-63 402L-80 403L-91 404L-97 404L-99 403L-101 374L-101 358L-99 350L-97 341L-98 339L-106 333L-108 327L-104 282L-101 245L-102 219L-100 202L-100 192L-102 187L-101 186L-99 186L-60 178Z",
  "M44 175L46 174L73 177L101 184L102 185L101 189L102 207L101 227L105 293L109 325L109 330L107 333L96 340L95 342L99 357L102 370L100 385L99 402L98 403L86 402L61 399L50 392L42 380L36 365L32 350L15 261L8 223L10 222L21 218L31 208L37 197L40 189Z",
  "M-103 188L-102 188L-100 192L-100 202L-102 219L-101 245L-104 282L-108 324L-107 334L-122 361L-138 387L-165 428L-209 491L-211 492L-215 490L-240 475L-258 464L-260 462L-260 460L-253 448L-246 433L-206 362L-201 352L-192 339L-185 326L-163 294L-143 258L-135 245L-129 233L-121 222L-107 210L-105 191Z",
  "M103 186L104 189L105 204L106 207L112 212L120 221L130 232L143 252L152 267L157 279L166 290L171 304L179 315L185 327L193 339L199 351L209 366L227 398L232 410L240 422L246 434L261 460L260 461L257 464L241 474L217 488L213 490L211 490L169 424L161 411L155 398L142 385L133 374L124 360L109 333L109 325L105 293L101 227L102 207L101 189Z",
];

/** A piece with its 10 mm seam allowance: a wide ink stroke, the paper over all but its edge, then the seam line. */
function Piece({ d, x, y, flip = false }: { d: string; x: number; y: number; flip?: boolean }) {
  return <g transform={`translate(${x} ${y})${flip ? " scale(-1 1)" : ""}`} strokeLinejoin="round">
    <path d={d} className="pa-cut"/><path d={d} className="pa-paper"/><path d={d} className="pa-seam"/>
  </g>;
}

/** One reading, drawn as that length of tape measure: a tick each 5 cm, a long one each 10. */
function Tape({ y, name, cm }: { y: number; name: string; cm: number }) {
  const u = 4.5, ticks = Array.from({ length: Math.floor((cm - .1) / 5) }, (_, i) => (i + 1) * 5);
  return <g transform={`translate(150 ${y})`}>
    <text x={-22} y={36} textAnchor="end">{name}</text>
    <rect width={cm * u} height={54} className="pa-tape"/>
    {ticks.map(t => <path key={t} d={`M${t * u} 54v${t % 10 ? -12 : -24}`} className="pa-tick"/>)}
    <text x={cm * u + 16} y={37} className="pa-value">{cm} cm</text>
  </g>;
}

const sheets = [0, 1, 2, 3].flatMap(i => [0, 1].map(j => [38 + i * 178, 10 + j * 253] as const));

const art = {
  measure: <svg viewBox="0 0 720 480">
    <Tape y={62} name="Height" cm={92}/><Tape y={162} name="Chest" cm={54}/>
    <Tape y={262} name="Waist" cm={53}/><Tape y={362} name="Hip" cm={58}/>
  </svg>,
  fit: <svg viewBox="-396 36 828 552">
    <path d={body} className="pa-body"/>
    {tapes.map(([cm, d, y]) => <g key={cm}><path d={d} className="pa-loop"/>
      <path d={`M112 ${y}H322`} className="pa-lead"/><text x={334} y={y + 12} className="pa-value">{cm}</text></g>)}
  </svg>,
  draft: <svg viewBox="0 0 747 498">
    <Piece d={sleeve} x={148} y={82}/><Piece d={front} x={306} y={368}/><Piece d={back} x={522} y={368}/>
    <path d="M148 300V160M420 330V210M566 320V200" className="pa-grain"/>
  </svg>,
  check: <svg viewBox="0 0 390 260">
    <Piece d={back} x={4} y={232}/><Piece d={front} x={236} y={232}/>
    {[0, .25, .5, .75, 1].map(t => { const y = 242 - 103.4 * t; return <path key={t} d={`M${164 + 5 * t} ${y}H${241 - 5 * t}`} className="pa-stitch"/>; })}
    <g transform="translate(203 78)"><circle r={25} className="pa-pass"/><path d="M-10 1L-3 8L11 -8" className="pa-tickmark"/></g>
  </svg>,
  sew: <svg viewBox="-354 12 708 472">
    <path d={form} className="pa-body"/>{jacket.map(d => <path key={d.slice(0, 12)} d={d} className="pa-cloth"/>)}
  </svg>,
  make: <svg viewBox="0 0 774 516">
    <clipPath id="pa-sheets">{sheets.map(([x, y]) => <rect key={`${x} ${y}`} x={x} y={y} width={171} height={242}/>)}</clipPath>
    {sheets.map(([x, y]) => <rect key={`${x} ${y}`} x={x} y={y} width={171} height={242} className="pa-sheet"/>)}
    <g clipPath="url(#pa-sheets)"><Piece d={sleeve} x={166} y={88}/><Piece d={front} x={308} y={384}/><Piece d={back} x={520} y={384}/></g>
    {[213, 391, 569].map(x => <path key={x} d={`M${x} 238l14 19l-14 19l-14 -19z`} className="pa-mark"/>)}
  </svg>,
} as const;

export type Step = keyof typeof art;
export default function PipelineArt({ step }: { step: Step }) {
  return <span className="pa" aria-hidden="true">{art[step]}</span>;
}
