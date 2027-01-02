//! A video page: opened, waited for, and moved to any second.

use std::time::Duration;

use serde_json::{Value, json};

use crate::{
    Error, Job,
    browser::{Browser, Page},
};

/// Collects the errors of the page from its very first line.
const LISTEN: &str = "window.__problems=[];addEventListener('error',e=>{const u=e.target&&(e.target.src||e.target.href);\
__problems.push(u?'missing file: '+String(u).split('/').slice(-2).join('/'):'code error: '+String(e.message).slice(0,200)+\
(e.lineno?' (line '+e.lineno+')':''))},true);addEventListener('unhandledrejection',e=>\
__problems.push('code error: '+String(e.reason&&e.reason.message||e.reason).slice(0,200)));";

/// Watches over the footage a page draws. Shared with the recorder for macOS.
const FOOTAGE: &str = include_str!("../../../assets/page-footage.js");

/// Waits for the timelines, fonts and pictures, then defines `__twShow(t)`, which shows second `t`.
const PREPARE: &str = "
const t0=Date.now(),co=()=>window.__timelines&&Object.keys(window.__timelines).length;
while(!co()&&Date.now()-t0<20000&&!(__problems.some(x=>x.startsWith('code error'))&&Date.now()-t0>1500))await new Promise(r=>setTimeout(r,50));
if(!co())return false; await document.fonts.ready;
await Promise.race([Promise.all([...document.images].map(i=>{i.decoding='sync';return i.decode().catch(()=>{})})),new Promise(r=>setTimeout(r,8000))]);
const C=[...document.querySelectorAll('.clip')].map(e=>[e,+e.dataset.start,+e.dataset.start+ +e.dataset.duration]),L=Object.values(window.__timelines);
window.__twShow=t=>{window.__twTime=t;for(const[e,a,b]of C)e.style.visibility=t>=a&&t<b?'visible':'hidden';for(const l of L)l.pause().time(t,false)};
const s=document.createElement('style');s.textContent='*{pointer-events:auto!important}html{overflow:hidden!important}';document.head.append(s);return true";

/// Opens the page. The answer says whether it has a timeline.
pub async fn open(browser: &Browser, address: &str, job: &Job, exporting: bool) -> Result<(Page, bool), Error> {
    let script = if exporting { "window.__twExport=1" } else { "" };
    let page = browser.page(job.width, job.height, &format!("{LISTEN}{script}\n{FOOTAGE}")).await?;
    let ready = load(&page, address).await?;
    Ok((page, ready))
}

async fn load(page: &Page, address: &str) -> Result<bool, Error> {
    let address = format!("http://{address}/index.html");
    let mut tries = 0;
    while let Err(e) = page.go(&address, Duration::from_secs(15)).await {
        tries += 1;
        if tries == 3 {
            return Err(e);
        }
    }
    Ok(page.run(PREPARE, json!({})).await? == Value::Bool(true))
}

/// Shows second `t` and waits until the page says its pictures for that second are in place. When its footage does
/// not come, the page is opened once more; `prepare` is run there first.
pub async fn show(page: &Page, address: &str, t: f64, picture: &str, prepare: &str) -> Result<(), Error> {
    if is_shown(page, t, picture).await? {
        return Ok(());
    }
    load(page, address).await?;
    page.run(prepare, json!({})).await?;
    if is_shown(page, t, picture).await? { Ok(()) } else { Err(Error::LateFootage) }
}

async fn is_shown(page: &Page, t: f64, picture: &str) -> Result<bool, Error> {
    let answer = page.run(
        "window.__twFrame=still;window.__twRecord=1;__twShow(t);if(window.__twWait)await window.__twWait();\
return !window.__twFootage||await window.__twFootage()",
        json!({"t": t, "still": picture}),
    );
    Ok(answer.await? != Value::Bool(false))
}
