// Desktop navigation is scoped to an already mounted conversation. No paths
// or file content are sent back through workspace.inspect.
export type PreviewCommand = {target:'reference'; id:string} & (
  {action:'open'; reference:string; seq:number} | {action:'next'|'previous'|'close'}
);
type Panel = {
  show: (command:PreviewCommand) => void;
  inspect: () => Record<string, number | boolean>;
};
const panels = new Map<string,Panel>();
export function registerPreview(id:string, panel:Panel) {
  panels.set(id,panel);
  return () => { if (panels.get(id) === panel) panels.delete(id); };
}
export function inspectPreview(id:string) {
  return panels.get(id)?.inspect() ?? {matched:false};
}
export function showPreview(value:unknown) {
  if (!value || typeof value !== 'object') return;
  const p = value as PreviewCommand;
  if (p.target !== 'reference' || typeof p.id !== 'string') return;
  if (p.action === 'open') {
    if (!Number.isSafeInteger(p.seq) || p.seq <= 0 || typeof p.reference !== 'string' || !p.reference.trim() ||
      Object.keys(p).length !== 5) return;
  } else if (!['next','previous','close'].includes(p.action) || Object.keys(p).length !== 3) return;
  panels.get(p.id)?.show(p);
}
