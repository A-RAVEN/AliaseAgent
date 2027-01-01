//! Packaged management client. Discovery is offline. Every live operation
//! verifies the loopback endpoint before sending user input.
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::{env, fmt::Display, io::Read, process::ExitCode, time::Duration};
use tokio::net::TcpStream;
use tokio::time::{Instant, sleep, timeout};
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

#[path = "../wire_limits.rs"]
mod wire_limits;
#[path = "../external_guide.rs"]
mod external_guide;
#[path="../caller_key.rs"] mod caller_key;
#[path="aliasagent/participant.rs"] mod participant;
#[path="aliasagent/dev_group.rs"] mod dev_group;
#[path="aliasagent/feedback_cli.rs"] mod feedback_cli;
use wire_limits::MAX_TEXT;

#[path = "aliasagent/profile.rs"]
mod profile;
use profile::Endpoint;

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
enum Error {
    Input(String),
    Connection(String),
    Method(Value),
}

fn connection(error: impl Display) -> Error {
    Error::Connection(error.to_string())
}

fn usage() -> String {
    include_str!("aliasagent/usage.txt").replace(
        "@version@",
        option_env!("ALIASAGENT_RELEASE_VERSION").unwrap_or("dev"),
    )
}

fn methods() -> Vec<Value> {
    let catalog: Vec<Value> =
        serde_json::from_str(include_str!("aliasagent/methods.json")).expect("embedded RPC catalog");
    #[cfg(feature = "mobile-fixture")]
    let catalog = {
        let mut entries = catalog;
        entries.push(json!({
            "method": "workspace.paired",
            "parameters": {
                "action": "counts / peer / expire / dropPing / prepareGroup / submitGroup / prepareMessage / sendMessage / joinMember",
                "id": "prepareMessage、sendMessage、joinMember 必填当前群 ID，其他动作不接受"
            },
            "required": ["action"],
            "conditions": ["仅限配对验收构建、本机管理 CLI、test 根。除 counts 外需要唯一配对窗口。"],
            "paramsExample": {"action": "counts"},
            "resultExample": {"create": 0, "send": 0, "add": 0}
        }));
        entries
    };
    catalog
}

#[derive(Debug)]
struct Task {
    params: Value,
    wait: Option<Duration>,
}

fn positive_integer(text: &str) -> Option<u64> {
    let text = text.trim();
    let unsigned = text.strip_prefix('+').unwrap_or(text);
    if let Some(hex) = unsigned
        .strip_prefix("0x")
        .or_else(|| unsigned.strip_prefix("0X"))
    {
        u64::from_str_radix(hex, 16).ok()
    } else {
        unsigned.parse().ok()
    }
}

fn task(args: &[String]) -> Result<Task> {
    let invalid = || Error::Input(usage());
    let wait = match args.first().map(String::as_str) {
        Some("wait") => true,
        Some("status") => false,
        _ => return Err(invalid()),
    };
    let allowed = |s: &str| matches!(s, "--group" | "--send-id") || wait && s == "--timeout";
    let mut opts = std::collections::HashMap::new();
    for pair in args[1..].chunks(2) {
        let [key, value] = pair else {
            return Err(invalid());
        };
        if !allowed(key)
            || value.trim().is_empty()
            || allowed(value)
            || opts.insert(key.as_str(), value.as_str()).is_some()
        {
            return Err(invalid());
        }
    }
    let seconds = positive_integer(opts.get("--timeout").copied().unwrap_or("60"))
        .filter(|n| *n > 0 && *n <= i64::MAX as u64 / 1_000_000)
        .ok_or_else(invalid)?;
    let group = opts.get("--group").ok_or_else(invalid)?;
    let send = opts.get("--send-id").ok_or_else(invalid)?;
    Ok(Task {
        params: json!({"groupId":group,"clientSendId":send}),
        wait: wait.then(|| Duration::from_secs(seconds)),
    })
}

fn task_exit(value: &Value) -> Result<Option<u8>> {
    if !value.is_object() {
        return Err(Error::Method(json!(
            "group.task.get 的结果必须是 JSON 对象"
        )));
    }
    match value["status"].as_str() {
        Some("completed") => Ok(Some(0)),
        Some("failed" | "superseded" | "cancelled" | "interrupted" | "indeterminate") => {
            Ok(Some(6))
        }
        Some("unknown" | "accepted" | "running") => Ok(None),
        _ => Err(Error::Method(json!(format!(
            "group.task.get 返回未知状态 {}",
            value["status"]
        )))),
    }
}

fn stdin_object(raw: &[u8]) -> Result<Value> {
    let source = std::str::from_utf8(raw)
        .map_err(|e| Error::Input(e.to_string()))?
        .trim_start_matches('\u{feff}')
        .trim();
    if source.is_empty() {
        return Ok(json!({}));
    }
    let value: Value = serde_json::from_str(source).map_err(|e| Error::Input(e.to_string()))?;
    if !value.is_object() {
        return Err(Error::Input("标准输入必须是 UTF-8 JSON 对象".into()));
    }
    Ok(value)
}

fn response(id: u64, method: &str, text: &str) -> Result<Option<Value>> {
    let mut parsed: Value =
        serde_json::from_str(text).map_err(|_| connection("核心返回无效 JSON"))?;
    if parsed["jsonrpc"] != "2.0" {
        return Err(connection("核心返回无效 RPC 消息"));
    }
    if parsed["id"] != id {
        return Ok(None); // notifications share the same connection
    }
    if parsed["error"].is_object() {
        let mut error = parsed["error"].take();
        if id == 1 {
            return Err(connection(format!("核心身份核验失败：{error}")));
        }
        if method == "group.task.get" && error["code"] == -32601 {
            error["method"] = json!(method);
            error["hint"] = json!("目标核心未提供群任务查询，请核对核心与 CLI 版本。");
        }
        return Err(Error::Method(error));
    }
    parsed
        .get_mut("result")
        .map(|v| Some(v.take()))
        .ok_or_else(|| connection("RPC 响应缺少 result"))
}

async fn request(socket: &mut Socket, id: u64, method: &str, params: &Value) -> Result<Value> {
    let body = json!({"jsonrpc":"2.0","id":id,"method":method,"params":params});
    // Long processing/transfer is supervised by the owner of the operation.
    // This caller may be cancelled but must never retry an accepted request.
    let supervised = id != 1 && (method.starts_with("video.") ||
        matches!(method, "mcp.register" | "provider.probe" | "reference.preview" |
                         "message.query" | "tool.detail"));
    let exchange = async {
        socket
            .send(Message::Text(body.to_string().into()))
            .await
            .map_err(connection)?;
        while let Some(frame) = socket.next().await {
            match frame.map_err(connection)? {
                Message::Text(text) => {
                    if let Some(result) = response(id, method, &text)? {
                        return Ok(result);
                    }
                }
                Message::Ping(_) | Message::Pong(_) => continue,
                Message::Close(_) => break,
                _ => return Err(connection("核心返回了非文本消息")),
            }
        }
        Err(connection("核心关闭了连接"))
    };
    if supervised {
        exchange.await
    } else {
        timeout(Duration::from_secs(if id == 1 {5} else {300}),exchange).await.map_err(connection)?
    }
}

async fn mobile(port: u16, action: &str, params: &Value) -> Result<Value> {
    let action = if action == "apply" { "enable" } else { action };
    let origin = format!("http://127.0.0.1:{port}");
    let client = reqwest::Client::builder()
        .no_proxy()
        .user_agent("aliasagent-native-cli/1")
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(connection)?;
    let reply = client
        .post(format!("{origin}/mobile-control/{action}"))
        .header("Origin", origin)
        .json(params)
        .send()
        .await
        .map_err(connection)?;
    if reply.status() != reqwest::StatusCode::OK {
        return Err(Error::Method(
            json!({"action":action,"httpStatus":reply.status().as_u16()}),
        ));
    }
    let value: Value = reply
        .json()
        .await
        .map_err(|_| connection("移动访问控制返回无效 JSON"))?;
    if !value.is_object() {
        return Err(connection("移动访问控制响应须为 JSON 对象"));
    }
    Ok(value)
}

fn check_creation_capability(method: &str, params: &Value, ping: &Value) -> Result<()> {
    if method == "group.create"
        && (params.get("members").is_some() || params.get("clientRequestId").is_some())
        && ping["atomicGroupCreate"] != true
    {
        return Err(Error::Input(
            "目标核心不支持多人建群和请求核对，请先升级".into(),
        ));
    }
    Ok(())
}

#[path = "aliasagent/draft_video.rs"]
mod draft_video;

async fn upload_video(socket:&mut Socket,p:&Value)->Result<Value>{
    use base64::{Engine,engine::general_purpose::STANDARD};
    use sha2::{Digest,Sha256};
    let path=p["path"].as_str().ok_or_else(||Error::Input("需要本地视频 path".into()))?;
    let file=std::fs::File::open(path).map_err(|e|Error::Input(e.to_string()))?;
    let mut bytes=vec![];
    file.take(32*1024*1024+1).read_to_end(&mut bytes).map_err(|e|Error::Input(e.to_string()))?;
    let started=request(socket,2,"video.upload.begin",&json!({"groupId":p["groupId"],"bytes":bytes.len(),"sha256":format!("{:x}",Sha256::digest(&bytes))})).await?;
    let id=&started["uploadId"];
    let size=started["partBytes"].as_u64().filter(|s|*s>0&&*s<=524288).ok_or_else(||Error::Input("无效分块大小".into()))?;
    let result=async {
        for (i,chunk) in bytes.chunks(size as usize).enumerate(){
            request(socket,3+i as u64,"video.upload.part",&json!({"uploadId":id,"part":i,"data":STANDARD.encode(chunk)})).await?;
        }
        request(socket,100,"video.upload.finish",&json!({"uploadId":id,"filename":std::path::Path::new(path).file_name().and_then(|s|s.to_str())})).await
    }.await;
    if result.is_err(){let _=request(socket,101,"video.upload.abort",&json!({"uploadId":id})).await;}
    result
}

#[path = "aliasagent/save_mix.rs"]
mod save_mix;

async fn call(endpoint: &Endpoint, method: &str, params: &Value, is_mobile: bool) -> Result<Value> {
    let config = WebSocketConfig::default()
        .max_frame_size(Some(MAX_TEXT))
        .max_message_size(Some(MAX_TEXT));
    let (mut socket, _) = timeout(
        Duration::from_secs(5),
        connect_async_with_config(endpoint.url(), Some(config), false),
    )
    .await
    .map_err(connection)?
    .map_err(connection)?;
    let result = async {
        let ping = request(&mut socket, 1, "core.ping", &json!({})).await?;
        endpoint.verify(&ping)?;
        check_creation_capability(method, params, &ping)?;
        if matches!(method, "message.query" | "tool.detail")
            && (params["bytePaging"] == true || params["publicOnly"] == true || params["privateMemberId"].is_string() || params["omitActivity"]==true)
            && ping["historyChunks"] != true
        {
            return Err(Error::Input("此核心不支持公开筛选和分段历史，请升级后重新读取".into()));
        }
        if method=="group.draft.importVideo" && !is_mobile {
            draft_video::import(&mut socket,params).await
        } else if method=="video.read" && params.get("dest").is_some() && !is_mobile {
            save_mix::save(&mut socket,method,params).await
        } else if matches!(method,"audio.preview"|"audio.export") && params.get("version").is_some() && params.get("dest").is_some() && !is_mobile {
            save_mix::save(&mut socket,method,params).await
        } else if matches!(method,"music.midi"|"music.parts") && params.get("dest").is_some() && !is_mobile {
            use base64::{Engine,engine::general_purpose::STANDARD};
            use std::io::Write;
            let mut q=params.clone();
            let dest=q.as_object_mut().unwrap().remove("dest").unwrap();
            let path=dest.as_str().ok_or_else(||Error::Input("请指定新文件".into()))?;
            let mut result=request(&mut socket,2,method,&q).await?;
            let data=result.as_object_mut().and_then(|m|m.remove(if method=="music.midi"{"midi"}else{"wav"})).ok_or_else(||Error::Input("未生成文件".into()))?;
            let bytes=STANDARD.decode(data.as_str().unwrap_or_default()).map_err(|e|Error::Input(e.to_string()))?;
            std::fs::File::create_new(path).and_then(|mut f|f.write_all(&bytes)).map_err(|e|Error::Input(e.to_string()))?;
            result["dest"]=dest;Ok(result)
        } else if method=="music.play" && !is_mobile {
            let mut q=params.clone();
            q["target"]=json!("video");q["action"]=json!("music");
            q["id"]=q.as_object_mut().unwrap().remove("audioId").unwrap_or_default();
            request(&mut socket,2,"workspace.show",&q).await
        } else if method=="audio.play" && !is_mobile {
            let mut q=json!({"target":"video","id":params["audioId"],"action":params.get("action").cloned().unwrap_or(json!("play"))});
            for key in ["timeMs","version","mode","track","startMs","endMs"]{
                if let Some(v)=params.get(key){q[key]=v.clone();}
            }
            request(&mut socket,2,"workspace.show",&q).await
        } else if method=="video.upload"||method=="audio.import"{
            upload_video(&mut socket,params).await
        } else if is_mobile {
            // Keep the verified listener's WebSocket open during the HTTP request.
            mobile(endpoint.port, method, params).await
        } else if method == "core.ping" && params.as_object().is_some_and(|p| p.is_empty()) {
            Ok(ping)
        } else {
            request(&mut socket, 2, method, params).await
        }
    }
    .await;
    let _ = timeout(Duration::from_secs(1), socket.close(None)).await;
    result
}

async fn wait_task(endpoint: &Endpoint, params: &Value, budget: Duration) -> Result<(u8, Value)> {
    let started = Instant::now();
    let mut last = json!({});
    let remaining = || budget.saturating_sub(started.elapsed());
    while !remaining().is_zero() {
        let Ok(value) = timeout(remaining(), call(endpoint, "group.task.get", params, false)).await
        else {
            break;
        };
        last = value?;
        if let Some(code) = task_exit(&last)? {
            return Ok((code, last));
        }
        sleep(remaining().min(Duration::from_millis(250))).await;
    }
    let mut result = params.clone();
    result
        .as_object_mut()
        .unwrap()
        .extend(last.as_object().unwrap().clone());
    result["timedOut"] = json!(true);
    Ok((5, result))
}

const DAILY_SHUTDOWN_REFUSED: &str = "日常正式版（daily）仅允许人类用户通过桌面窗口或托盘关闭；外部 Agent 不得关闭或重启运行中的 AliasAgent。发布升级确需停服时，请显式追加 --allow-daily-shutdown。";

fn is_subcommand(arg: &str) -> bool {
    matches!(
        arg,
        "methods" | "call" | "task" | "mobile" | "participant" | "dev-group" | "guide" | "feedback"
    )
}

fn strip_allow_daily_shutdown(args: &[String]) -> Result<(Vec<String>, bool)> {
    let mut cleaned = Vec::with_capacity(args.len());
    let mut allow_daily_shutdown = false;
    let mut options = true;
    for arg in args {
        if options && arg == "--allow-daily-shutdown" {
            if allow_daily_shutdown {
                return Err(Error::Input("Duplicate --allow-daily-shutdown".into()));
            }
            allow_daily_shutdown = true;
            continue;
        }
        if options && is_subcommand(arg) {
            options = false;
        }
        cleaned.push(arg.clone());
    }
    Ok((cleaned, allow_daily_shutdown))
}

fn check_daily_shutdown(
    command: &str,
    method: &str,
    profile: &str,
    allow_daily_shutdown: bool,
) -> Result<()> {
    if command == "call"
        && method == "core.shutdown"
        && profile == "daily"
        && !allow_daily_shutdown
    {
        return Err(Error::Input(DAILY_SHUTDOWN_REFUSED.into()));
    }
    Ok(())
}

async fn run(args: &[String], target: &mut Option<String>) -> Result<u8> {
    let (args, allow_daily_shutdown) = strip_allow_daily_shutdown(args)?;
    let index = args
        .iter()
        .position(|s| is_subcommand(s))
        .unwrap_or(args.len());
    let options = profile::Options::parse(&args[..index])?;
    if options.help {
        print!("{}", usage());
        return Ok(0);
    }
    let command = args
        .get(index)
        .ok_or_else(|| Error::Input(usage()))?
        .as_str();
    let trailing = &args[index + 1..];
    if command == "guide" {
        return feedback_cli::execute_guide(&options, trailing);
    }
    if command == "feedback" {
        return feedback_cli::execute_feedback(options, trailing).await;
    }
    if command == "participant" {
        return participant::execute(&options.endpoint()?, trailing).await;
    }
    if command == "dev-group" {
        let ep = options.endpoint()?;
        *target = Some(format!("{} {}", ep.profile, ep.url()));
        return dev_group::execute(&ep, trailing).await;
    }
    let is_mobile = command == "mobile";
    let task = if command == "task" {
        Some(task(trailing)?)
    } else {
        None
    };
    let catalog = methods();
    if command == "methods" && trailing.is_empty() {
        println!(
            "{}",
            json!(catalog.iter().map(|m| &m["method"]).collect::<Vec<_>>())
        );
        return Ok(0);
    }
    let name = trailing.first().ok_or_else(|| Error::Input(usage()))?;
    let empty = (is_mobile || command == "call") && trailing.len() == 2 && trailing[1] == "--empty";
    let entry = catalog.iter().find(|e| e["method"] == name.as_str());
    let valid = if is_mobile {
        matches!(
            name.as_str(),
            "status" | "probe" | "enable" | "apply" | "disable" | "pair" | "revoke"
        )
    } else {
        entry.is_some()
    };
    if task.is_none() && (!valid || !empty && trailing.len() != 1) {
        return Err(Error::Input(format!(
            "方法或参数无效：{}",
            trailing.join(" ")
        )));
    }
    if command == "methods" {
        let mut help = entry.unwrap().clone();
        help["documentation"] = json!("Docs/user-guide/web-core-shim.md");
        help["errors"] = json!({
            "-32601":"目标核心未注册此方法，请核对版本。",
            "-32602":"参数或目标状态不符合要求，详见核心返回的 message。",
            "-32603":"核心执行错误，详见 message。"
        });
        println!("{help}");
        return Ok(0);
    }
    if command == "call" && name == "core.shutdown" && !allow_daily_shutdown {
        let profile = options.offline_profile()?;
        check_daily_shutdown(command, name, &profile, allow_daily_shutdown)?;
    }
    let params = if let Some(query) = &task {
        query.params.clone()
    } else if empty || is_mobile && matches!(name.as_str(), "status" | "probe" | "disable" | "pair") {
        json!({})
    } else {
        let mut bytes = Vec::new();
        std::io::stdin()
            .read_to_end(&mut bytes)
            .map_err(connection)?;
        stdin_object(&bytes)?
    };
    let endpoint = options.endpoint()?;
    *target = Some(format!("{} {}", endpoint.profile, endpoint.url()));
    let (code, result) = match task {
        Some(Task {
            wait: Some(duration),
            ..
        }) => wait_task(&endpoint, &params, duration).await?,
        Some(_) => (0, call(&endpoint, "group.task.get", &params, false).await?),
        None => (0, call(&endpoint, name, &params, is_mobile).await?),
    };
    println!("{result}");
    Ok(code)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let mut target = None;
    let result = run(&env::args().skip(1).collect::<Vec<_>>(), &mut target).await;
    let (code, kind, error) = match result {
        Ok(code) => return ExitCode::from(code),
        Err(Error::Input(reason)) => (2, "input", json!(reason)),
        Err(Error::Connection(reason)) => (3, "connection", json!(reason)),
        Err(Error::Method(reason)) => (4, "rpc", reason),
    };
    let mut diagnostic = json!({"kind":kind,"error":error});
    if let Some(target) = target {
        diagnostic["target"] = json!(target);
    }
    eprintln!("{diagnostic}");
    ExitCode::from(code)
}

#[cfg(test)]
#[path = "aliasagent/tests.rs"]
mod tests;
