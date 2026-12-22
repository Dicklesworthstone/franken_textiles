import { exhibitGroups, project, repo, workbenches } from "./links";
import "./site.css";

const year = 2026;

export default function SiteFooter() {
  return <footer className="ft-foot">
    <div className="wrap">
      <div className="ft-foot-lead">
        <p className="ft-foot-line">Measure. Draft. <em>Sew.</em></p>
        <p className="ft-foot-note">FrankenTextiles drafts the pattern, checks every seam, sews it on a body in simulation and writes the
          files your printer, projector, cutter or knitting machine needs. Free, with public source code, and it all runs on your device.</p>
      </div>
      <nav className="ft-foot-nav" aria-label="Site map">
        <div className="ft-foot-index" id="exhibits">{exhibitGroups.map(group => <div key={group.name}><h2 className="mono">{group.name}</h2>
          <ul>{group.items.map(item => <li key={item.href}><a href={item.href}>{item.label}</a></li>)}</ul></div>)}</div>
        <div><h2 className="mono">Workbenches</h2>
          <ul>{workbenches.map(item => <li key={item.href}><a href={item.href}>{item.label}</a></li>)}
            <li><a href="/workbench/calibration/calib-sheet-a4.pdf">Calibration sheet, A4</a></li>
            <li><a href="/workbench/calibration/calib-sheet-letter.pdf">Calibration sheet, Letter</a></li></ul></div>
        <div><h2 className="mono">The project</h2>
          <ul>{project.map(item => <li key={item.href}><a href={item.href}>{item.label}</a></li>)}
            <li><a href={repo}>Source on GitHub</a></li>
            <li><a href={`${repo}/blob/main/LICENSE`}>Licence</a></li></ul></div>
        <div className="ft-foot-privacy"><h2 className="mono">On your device</h2>
          <p>The workbenches run in your browser. Patterns, measurements and photographs you open stay on your device. Nothing is uploaded.</p>
          <p>Every body on this site is synthetic. No real person is measured or shown.</p></div>
      </nav>
      <div className="ft-foot-base">
        <a className="wordmark" href="/" aria-label="FrankenTextiles home"><span className="mark" aria-hidden="true"><i/><i/><i/><i/></span>Franken<span>Textiles</span></a>
        <p>© {year} Jeffrey Emanuel · MIT licence with the OpenAI/Anthropic rider</p>
        <a className="ft-foot-top" href="#top">Back to the top <span aria-hidden="true" className="arrow"/></a>
      </div>
    </div>
  </footer>;
}
