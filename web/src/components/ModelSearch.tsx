import { useId, useState } from 'react';
import type { CatalogEntry } from '../protocol';

export function capabilities(entry?: CatalogEntry, allowed = ['text','image']) {
  const inputs = entry?.modalities?.input?.filter(m => allowed.includes(m));
  const window = (entry?.context_window ?? 0)>0 ? String(entry?.context_window) : '';
  return { inputs:inputs?.length ? inputs : ['text'], known:!!inputs?.length, window };
}

export function ModelSearch({catalog, value, query, setQuery, pick, localDefault, external}:{
  catalog:CatalogEntry[]; value:string; query?:string; setQuery:(text?:string)=>void;
  pick:(id:string)=>void; localDefault?:string; external:boolean;
}) {
  const [active, setActive] = useState(-1);
  const [browsing, setBrowsing] = useState(false);
  const list = useId();
  const term = query?.trim().toLowerCase() ?? '';
  const results = catalog.filter(e => e.id?.trim() && (e.id+' '+(e.display_name ?? '')).toLowerCase().includes(term));
  const visible = browsing && results.length > 0;
  const choose = (id:string) => {setBrowsing(false);setActive(-1);pick(id)};
  return <span className="block" onBlur={e=>{if(!e.currentTarget.contains(e.relatedTarget as Node))setBrowsing(false)}}>
    <input data-testid="template-form-model" data-workspace-field="model" role="combobox"
      data-free-text={external ? 'true':'false'} placeholder={localDefault} value={query ?? value}
      aria-label="搜索或填写模型" aria-controls={list} aria-expanded={visible} aria-autocomplete="list"
      aria-activedescendant={visible && results[active] ? list+'-'+active : undefined}
      onFocus={()=>setBrowsing(true)} onClick={()=>setBrowsing(true)}
      onChange={e=>{setQuery(e.target.value);setBrowsing(true);setActive(-1)}}
      onKeyDown={e=>{
        if(e.nativeEvent.isComposing || e.keyCode===229) return;
        if(e.key==='Escape') {e.preventDefault(); e.stopPropagation(); setBrowsing(false);setQuery();setActive(-1);}
        if(results.length && (e.key==='ArrowDown'||e.key==='ArrowUp')){
          e.preventDefault();
          const n = e.key==='ArrowDown' ? (active+1)%results.length : active<=0 ? results.length-1 : active-1;
          setBrowsing(true); setActive(n);
          requestAnimationFrame(()=>document.getElementById(list+'-'+n)?.scrollIntoView?.({block:'nearest'}));
        }
        if(e.key==='Enter'){
          e.preventDefault();
          if(visible && results[active]?.id) choose(results[active].id!);
          else if(query!==undefined && (query.trim() || localDefault)) choose(query.trim());
        }
      }}
      className="mt-1 h-8 w-full rounded-card border border-line bg-surface px-2 text-sm text-fg"/>
    {visible && <span role="listbox" id={list} className="mt-1 block max-h-44 overflow-auto rounded-card border border-line bg-surface">
      {results.map((entry,n)=><button type="button" role="option" id={list+'-'+n} key={entry.id}
        aria-selected={active===n} className="block w-full px-2 py-2 text-left hover:bg-surface-2 aria-selected:bg-surface-2 [overflow-wrap:anywhere]"
        onMouseDown={e=>e.preventDefault()} onClick={e=>{e.preventDefault();choose(entry.id!)}}>
        {entry.display_name || entry.id}{entry.display_name && entry.display_name!==entry.id ? ' · '+entry.id : ''}
      </button>)}
    </span>}
  </span>;
}
