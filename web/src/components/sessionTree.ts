import type { Session } from '../protocol';

interface Branch {
  session: Session;
  children: Branch[];
  parent?: Branch;
}

// session.list is newest first. Insert each unseen path from its root down:
// a recent descendant brings its entire branch forward without splitting it.
export function sessionTree(sessions: Session[]) {
  const byId = new Map(sessions.map(s => [s.id, s]));
  const nodes = new Map<string, Branch>();
  const roots: Branch[] = [];
  for (const session of sessions) {
    const path: Branch[] = [];
    let item: Session | undefined = session;
    while (item && !nodes.has(item.id)) {
      const node: Branch = { session: item, children: [] };
      nodes.set(item.id, node);
      path.push(node);
      item = item.kind === 'group' && item.parentGroupId ? byId.get(item.parentGroupId) : undefined;
      if (item?.kind !== 'group') item = undefined;
    }
    // If the link loops back into this path, keep the branch reachable.
    let parent = item && nodes.get(item.id);
    if (parent && path.includes(parent)) parent = undefined;
    for (const node of path.reverse()) {
      node.parent = parent;
      (parent?.children ?? roots).push(node);
      parent = node;
    }
  }
  return { roots, nodes };
}

export function ancestors(tree: ReturnType<typeof sessionTree>, id: string | null) {
  const ids: string[] = [];
  let node = id ? tree.nodes.get(id)?.parent : undefined;
  while (node) {
    ids.push(node.session.id);
    node = node.parent;
  }
  return ids;
}

export function visibleRows(roots: Branch[], collapsed: ReadonlySet<string>) {
  type Row = { node: Branch; depth: number; last: boolean };
  const rows: Row[] = [];
  const pending: Row[] = [];
  function push(branches: Branch[], depth: number) {
    for (let i = branches.length - 1; i >= 0; --i) {
      pending.push({ node: branches[i], depth, last: i === branches.length - 1 });
    }
  }
  push(roots, 0);
  while (pending.length) {
    const row = pending.pop()!;
    rows.push(row);
    if (!collapsed.has(row.node.session.id)) push(row.node.children, row.depth + 1);
  }
  return rows;
}
