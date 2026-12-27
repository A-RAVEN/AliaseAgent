-- Once, while upgrading. Never infer a lost original from a later mutable row.
INSERT OR IGNORE INTO summary_originals SELECT id,source_proof,summary_json FROM summary_nodes;
INSERT OR IGNORE INTO history_labels SELECT m.id,g.name,1 FROM messages m JOIN group_members g
 ON m.session_id=g.group_session_id AND m.author=g.id WHERE m.visibility='public';
INSERT OR IGNORE INTO summary_legacy_ranges
 SELECT DISTINCT a.session_id,coalesce(a.member_id,''),json_extract(CASE WHEN json_valid(a.record) THEN a.record END,'$.purpose'),
   CASE WHEN json_extract(CASE WHEN json_valid(a.record) THEN a.record END,'$.purpose')='l2' THEN
     coalesce((SELECT max(id) FROM summary_nodes n WHERE n.session_id=a.session_id AND n.member_id IS a.member_id),0)
   ELSE coalesce((SELECT max(seq) FROM messages m WHERE m.session_id=a.session_id),0) END
 FROM gateway_attempts a WHERE json_extract(CASE WHEN json_valid(a.record) THEN a.record END,'$.historyVersion') IS NULL
 AND json_extract(CASE WHEN json_valid(a.record) THEN a.record END,'$.purpose') IN ('l1','l2','seam') AND a.status<>'rejected';
INSERT OR IGNORE INTO history_labels SELECT m.id,
 CASE WHEN e.source='@caller' THEN '应用外参与者（非用户授权） '||e.name||' ['||e.id||']' ELSE '外部参与者 '||e.name END,1
 FROM messages m JOIN external_participants e ON m.session_id=e.target AND m.author=e.id WHERE m.visibility='public';
