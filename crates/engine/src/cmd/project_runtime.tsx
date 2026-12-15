// Original Cami project runtime. Stable layer ids connect DOM elements to the design contract.
import { useEffect, useRef, useState, type ComponentType, type SyntheticEvent } from 'react';
import { screens } from './screens';
import rawSource from './cami-flows.json';

type Action = {type:string;dest?:number|string;url?:string;new_tab?:boolean;close_on_outside?:boolean;offset?:number[]};
type Interaction = {trigger:{type:string;ms?:number;key?:string};actions:Action[];duration_ms?:number;easing?:unknown;transition?:unknown};
type Flow = {source:string;name:string;interaction:Interaction};
type Contract={start:string;screens:{id:string;name:string;file:string}[];interactions:Flow[];pending:{source:string;reason:string}[]};
const source=rawSource as unknown as Contract;
const flows = source.interactions;
const views: Record<string, ComponentType> = screens;
const keyFor = (id:unknown) => String(id);
const easingFor = (value:unknown) => {const name=typeof value==='string'?value:'';return ({linear:'linear',easeIn:'ease-in',easeOut:'ease-out',easeInOut:'ease-in-out'}[name] ?? 'ease');};

export default function App() {
  const [screen,setScreen] = useState(source.start || source.screens[0]?.id || '');
  const [overlay,setOverlay] = useState<{id:string;outside:boolean}|null>(null);
  const [problem,setProblem] = useState('');
  const history = useRef<string[]>([]);
  const host = useRef<HTMLDivElement>(null);
  const animation = useRef<{duration:number;easing:string}>({duration:0,easing:'ease'});
  const active = useRef(screen);
  active.current=screen;
  function execute(i:Interaction) {
    animation.current={duration:(i.transition as {type?:string})?.type==='instant'?0:(i.duration_ms ?? 300),easing:easingFor(i.easing ?? '')};
    for (const a of i.actions) {
      const dest=keyFor(a.dest);
      switch(a.type) {
        case 'navigate':
          if(!views[dest]) {setProblem('This destination was not exported: '+dest);break;}
          history.current.push(active.current);active.current=dest;setScreen(dest);setOverlay(null);break;
        case 'back': {const prev=history.current.pop();if(prev){active.current=prev;setScreen(prev);}setOverlay(null);break;}
        case 'openOverlay': case 'swapOverlay':
          if(views[dest])setOverlay({id:dest,outside:a.close_on_outside!==false});
          else setProblem('This overlay was not exported: '+dest);break;
        case 'closeOverlay': setOverlay(null);break;
        case 'scrollTo': {
          const target=host.current?.querySelector<HTMLElement>(`[data-cami-id="${dest}"]`);
          target?.scrollIntoView({behavior:matchMedia('(prefers-reduced-motion: reduce)').matches?'instant':'smooth',block:'start'});
          break;
        }
        case 'openUrl': {
          try {const u=new URL(a.url ?? '',location.href);if(!['http:','https:','mailto:','tel:'].includes(u.protocol))throw Error();
          if(a.new_tab===false)location.assign(u.href);else window.open(u.href,'_blank','noopener,noreferrer');}
          catch {setProblem('Unsupported external URL');} break;
        }
        default: setProblem('This action needs implementation: '+a.type);
      }
    }
  }
  function dispatch(e:SyntheticEvent, kinds:string[], related?:EventTarget|null) {
    let element=e.target instanceof Element?e.target:null;
    while(element && element!==e.currentTarget) {
      if(related instanceof Node && element.contains(related)){element=element.parentElement;continue;}
      const id=element.getAttribute('data-cami-id');
      const found=flows.filter(f=>f.source===id && kinds.includes(f.interaction.trigger.type));
      if(found.length) {e.stopPropagation();found.forEach(f=>execute(f.interaction));return;}
      element=element.parentElement;
    }
  }
  useEffect(()=>{
    if(!host.current || matchMedia('(prefers-reduced-motion: reduce)').matches)return;
    const {duration,easing}=animation.current;
    const a=host.current.animate([{opacity:0},{opacity:1}],{duration,easing});
    return ()=>a.cancel();
  },[screen,overlay?.id]);
  useEffect(()=>{
    const scope=overlay?.id ?? screen;
    const activeHost=overlay?host.current?.querySelector('.cami-overlay'):host.current?.querySelector('main');
    const present=(id:string)=>Boolean(activeHost?.querySelector(`[data-cami-id="${id}"]`));
    const timers=flows.filter(f=>f.interaction.trigger.type==='afterDelay' && present(f.source)).map(f=>setTimeout(()=>execute(f.interaction),Math.min(Math.max(f.interaction.trigger.ms??0,0),600000)));
    function key(e:KeyboardEvent) {
      if(e.target instanceof HTMLElement && (e.target.isContentEditable || ['INPUT','TEXTAREA','SELECT'].includes(e.target.tagName)))return;
      flows.filter(f=>present(f.source) && f.interaction.trigger.type===(e.type==='keydown'?'keyPress':'keyRelease') && f.interaction.trigger.key?.toLowerCase()===e.key.toLowerCase()).forEach(f=>execute(f.interaction));
    }
    document.addEventListener('keydown',key);document.addEventListener('keyup',key);
    return ()=>{timers.forEach(clearTimeout);document.removeEventListener('keydown',key);document.removeEventListener('keyup',key);};
  },[screen,overlay?.id]);
  const Screen=views[screen];const Overlay=overlay?views[overlay.id]:null;
  return <>
    <div ref={host} onClick={e=>dispatch(e,['onClick'])}
      onMouseOver={e=>{if(e.relatedTarget instanceof Node && (e.target as Element).contains(e.relatedTarget))return;dispatch(e,['onHover','mouseEnter'],e.relatedTarget);}}
      onMouseOut={e=>{if(e.relatedTarget instanceof Node && (e.target as Element).contains(e.relatedTarget))return;dispatch(e,['mouseLeave'],e.relatedTarget);}}
      onKeyDown={e=>{if((e.key==='Enter'||e.key===' ') && (e.target as HTMLElement).getAttribute('role')==='button'){e.preventDefault();dispatch(e,['onClick']);}}}
      onMouseDown={e=>dispatch(e,['onPress','mouseDown'])} onMouseUp={e=>dispatch(e,['mouseUp'])}>
      <main className="cami-screen" aria-label="Design screen">{Screen?<Screen/>:<p>No exported screen</p>}</main>
      {Overlay && overlay && <div className="cami-overlay" role="dialog" aria-modal="true" aria-label="Design overlay" onClick={e=>{if(e.target===e.currentTarget && overlay.outside)setOverlay(null);}}><Overlay/></div>}
    </div>
    {(source.pending.length>0 || problem) && <details className="cami-pending"><summary>Flow review ({source.pending.length}) {problem}</summary><ul>{source.pending.map((p,index)=><li key={index}>{p.reason} — layer {p.source}</li>)}</ul></details>}
  </>;
}
