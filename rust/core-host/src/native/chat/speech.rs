//! Live group speech. The scheduler owns member leases, the FIFO owns the microphone.
use super::*;
use futures_util::FutureExt;
use tokio::sync::OwnedMutexGuard;

type Guard = OwnedMutexGuard<()>;

// Poll once at admission so spawn order cannot reorder speaker or message tickets.
pub(super) fn reserve(floor: Arc<AsyncMutex<()>>) -> impl Future<Output = Guard> + Send + 'static {
    let mut ticket = Box::pin(floor.lock_owned());
    let ready = ticket.as_mut().now_or_never();
    async move {
        match ready {
            Some(guard) => guard,
            None => ticket.await,
        }
    }
}

#[derive(Default)]
struct Queue {
    pending: HashMap<String, (String, tokio::sync::oneshot::Sender<()>, Value)>,
    receipts: HashMap<String, (String, Value)>,
    workers: Vec<tokio::task::JoinHandle<Result<(), RpcError>>>,
    closed: bool,
}

pub(super) struct Speech {
    floor: Arc<AsyncMutex<()>>,
    front: Mutex<Option<Guard>>,
    queue: Mutex<Queue>,
    cursor: Mutex<i64>,
    submitted: Mutex<Option<(i64,String)>>,
}
impl Speech {
    pub fn new(floor: Arc<AsyncMutex<()>>, front: Guard, cursor: i64) -> Self {
        Self {
            floor,
            front: Mutex::new(Some(front)),
            queue: Mutex::default(),
            cursor: Mutex::new(cursor),
            submitted: Mutex::default(),
        }
    }
    pub fn handoff(&self) {
        self.front.lock().unwrap().take();
    }
    pub fn foreground(&self) -> bool {
        self.front.lock().unwrap().is_some()
    }
    pub async fn finish(&self, turn: &Turn, speak: bool) -> Result<(), RpcError> {
        let workers = {
            let mut q = self.queue.lock().unwrap();
            q.closed = true;
            std::mem::take(&mut q.workers)
        };
        let mut error = None;
        for worker in workers {
            if let Err(e) = worker
                .await
                .unwrap_or_else(|e| Err(failed(format!("speech_worker: {e}"))))
            {
                error = Some(e);
            }
        }
        if let Some(e) = error {
            return Err(e);
        }
        if speak && !self.foreground() && !turn.cancelled() {
            let mut stop = turn.stop.clone();
            tokio::select! {
                _=stop.changed()=>{},
                guard=self.floor.clone().lock_owned()=>{*self.front.lock().unwrap()=Some(guard);}
            }
        }
        Ok(())
    }
    fn publish(turn: &Turn, body: String, detail: Value) -> RpcResult {
        let delivery=detail["source"]=="submit" && detail["workSeq"].is_i64();
        let row = ledger::progress(turn, body, detail)?;
        if delivery && let Some(speech)=&turn.speech && let Some(seq)=row["seq"].as_i64() {
            *speech.submitted.lock().unwrap()=Some((seq,row["content"].as_str().unwrap_or_default().to_owned()));
        }
        let seq = row["seq"].clone();
        turn.event("assistant.message", row);
        Ok(json!({"status":"published","seq":seq}))
    }
    fn send(&self, turn: &Turn, input: &Value, mut detail: Value, q: &mut Queue) -> RpcResult {
        let action = opt(input, "action")?.unwrap_or("send");
        if let Some(recipient)=input.get("notifyParticipantId") {
            if !recipient.is_null() {
                participation::check_mention(turn,required(input,"notifyParticipantId")?)?;
            }
            detail["notifyParticipantId"]=recipient.clone();
        }
        if matches!(action, "update" | "withdraw") {
            let id = required(input, "id")?;
            let entry = q
                .pending
                .get_mut(id)
                .ok_or_else(|| invalid("message_not_pending"))?;
            if action == "withdraw" {
                q.pending.remove(id);
                return Ok(json!({"status":"withdrawn","id":id}));
            }
            entry.0 = required(input, "message")?.to_owned();
            entry.2["audience"] = detail["audience"].clone();
            entry.2["attention"] = detail["attention"].clone();
            if input.get("notifyParticipantId").is_some() {entry.2["notifyParticipantId"]=detail["notifyParticipantId"].clone();}
            entry.2["edited"] = json!(true);
            return Ok(json!({"status":"queued","id":id}));
        }
        if action != "send" {
            return Err(invalid("invalid_message_action"));
        }
        let body = required(input, "message")?.to_owned();
        if self.foreground() {
            return Self::publish(turn, body, detail);
        }
        let mut ticket = Box::pin(self.floor.clone().lock_owned());
        if let Some(_guard) = ticket.as_mut().now_or_never() {
            return Self::publish(turn, body, detail);
        }
        let id = new_id();
        let (cancel, withdrawn) = tokio::sync::oneshot::channel();
        q.pending.insert(id.clone(), (body, cancel, detail));
        let key = id.clone();
        let t = turn.clone();
        let mut stop = t.stop.clone();
        q.workers.push(tokio::spawn(async move {
            let _guard = tokio::select! {
                biased;
                _=stop.changed()=>return Ok(()),
                _=withdrawn=>return Ok(()),
                guard=ticket=>guard,
            };
            let pending = t
                .speech
                .as_ref()
                .unwrap()
                .queue
                .lock()
                .unwrap()
                .pending
                .remove(&key);
            if let Some((text, _, detail)) = pending
                && !t.cancelled()
            {
                Self::publish(&t, text, detail)?;
            }
            Ok(())
        }));
        Ok(json!({"status":"queued","id":id}))
    }
    // Only a committed message in this exact step can answer its trigger.
    pub fn submitted(&self)->Option<(i64,String)> {
        self.submitted.lock().unwrap().clone()
    }
    fn read(&self, turn: &Turn, call:&Value) -> RpcResult {
        let mut cursor = self.cursor.lock().unwrap();
        let c = db(&turn.core)?;
        turn.validate(&c)?;
        let mut q=c.prepare("SELECT seq,author,role,content FROM messages WHERE session_id=? AND visibility='public' AND seq>max(?2,coalesce((SELECT history_after_seq FROM group_members WHERE group_session_id=?1 AND id=?3),-1)) ORDER BY seq LIMIT 50")?;
        let messages=q.query_map(params![turn.sid,*cursor,turn.member()], |r|Ok(json!({"seq":r.get::<_,i64>(0)?,"author":r.get::<_,Option<String>>(1)?,"role":r.get::<_,String>(2)?,"message":r.get::<_,String>(3)?})))?.collect::<rusqlite::Result<Vec<_>>>()?;
        let end=messages.last().map_or(*cursor,|m|m["seq"].as_i64().unwrap());
        let out=json!({"messages":messages,"cursor":end});
        if end!=*cursor {
            turn.check()?;
            continuation::save(&c,turn,call,&out.to_string(),Value::Null,None)?;
            *cursor=end;
        }
        Ok(out)
    }
}

pub(super) fn call(turn: &Turn, call: &Value) -> RpcResult {
    call_with_source(turn, call, "progress")
}

pub(super) fn call_with_source(turn: &Turn, call: &Value, source: &str) -> RpcResult {
    if call["name"]=="group_send" && source!="submit" && work::dispatch::pending(turn) {
        return Err(invalid(work::dispatch::hint(turn)));
    }
    let speech = turn
        .speech
        .as_ref()
        .ok_or_else(|| invalid("group_speech_unavailable"))?;
    turn.validate(&*db(&turn.core)?)?;
    let mut q = speech.queue.lock().unwrap();
    let id = required(call, "id")?;
    let fingerprint = digest(&json!([call["name"], call["input"]]));
    if let Some((hash, result)) = q.receipts.get(id) {
        if hash != &fingerprint {
            return Err(invalid("message_call_conflict"));
        }
        return Ok(result.clone());
    }
    if q.closed {
        return Err(invalid("speech_closed"));
    }
    let result = match required(call, "name")? {
        "group_read" => speech.read(turn,call)?,
        "group_send" => speech.send(turn, &call["input"], presentation::detail(turn,call,source), &mut q)?,
        _ => return Err(invalid("unknown_speech_action")),
    };
    let output = json!({"ok":true,"content":result.to_string()});
    q.receipts
        .insert(id.to_owned(), (fingerprint, output.clone()));
    Ok(output)
}

pub(super) fn configure(_system: &mut String, defs: &mut Value) {
    let tools = defs.as_array_mut().unwrap();
    tools.push(json!({"name":"group_send","description":"公开发言，不结束执行。前台立即发，后台按发言顺序排队。默认 send 提供 message。update 用 id 与 message 改稿，withdraw 用 id 撤回，仅限自己本轮的待发消息。","input_schema":{"type":"object","properties":{"notifyParticipantId":{"type":["string","null"],"description":"点名通知一名可见外部参与者，可能唤醒对方并产生模型费用。传其参与 ID。改稿省略保留，null 清除。"},"audience":presentation::audience(),"attention":presentation::attention(),"action":{"type":"string","enum":["send","update","withdraw"]},"id":{"type":"string"},"message":{"type":"string"}},"additionalProperties":false}}));
    tools.push(json!({"name":"group_read","description":"读取本轮可见位置或上次读取之后的群公开消息，每次最多 50 条。","input_schema":{"type":"object","properties":{},"additionalProperties":false}}));
}
