use super::*;
#[cfg(windows)]
pub(crate) fn movie(program: &Path) -> Vec<u8> {
    // Four identical red frames, one green, then red. No SDK, network or account.
    let out=std::process::Command::new(program.join("tools/ffmpeg.exe"))
        .args(["-v","error","-f","lavfi","-i","color=red:size=160x96:rate=10:duration=1",
        "-vf","drawbox=x=80:y=0:w=80:h=96:color=blue:t=fill,drawbox=x=0:y=0:w=80:h=96:color=green:t=fill:enable=eq(n\\,4)",
        "-c:v","libx264","-qp","0","-pix_fmt","yuv420p","-movflags","frag_keyframe+empty_moov","-f","mp4","pipe:1"]).output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}
#[cfg(windows)]
#[tokio::test]
async fn video_damaged_stream_releases_temp_and_slot() {
    let root=env::temp_dir().join(new_id());
    let mut core=fixture::core(&root);
    core.program=Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let bytes=movie(&core.program);
    let broken=&bytes[..16];
    assert_eq!(&broken[4..8],b"ftyp");
    assert!(decoder::probe(&core,broken).await.unwrap_err().message.contains("解码"));
    assert_eq!(fs::read_dir(root.join("video-tmp")).unwrap().count(),0);
    assert_eq!(decoder::probe(&core,&bytes).await.unwrap().pts.len(),10);
    assert_eq!(fs::read_dir(root.join("video-tmp")).unwrap().count(),0);
    drop(core);
    fs::remove_dir_all(root).unwrap();
}
#[cfg(windows)]
#[tokio::test]
async fn video_real_decode_crop_and_scope() {
    let root = env::temp_dir().join(new_id());
    let mut core = fixture::core(&root);
    core.program = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let bytes = movie(&core.program);
    let owner = "local";
    let upload = begin(
        &core,
        &json!({"bytes":bytes.len(),"sha256":digest(&bytes)}),
        owner,
    )
    .unwrap();
    let id = upload["uploadId"].as_str().unwrap();
    let chunk = json!({"part":0,"data":STANDARD.encode(&bytes)});
    assert!(part(&core, &chunk, "other", id).is_err());
    assert!(part(&core, &json!({"part":1,"data":"YQ=="}), owner, id).is_err());
    for _ in 0..2 {
        part(&core, &chunk, owner, id).unwrap();
    }
    assert!(
        part(
            &core,
            &json!({"part":0,"data":STANDARD.encode(vec![0;bytes.len()])}),
            owner,
            id
        )
        .is_err()
    );
    let info = finish(&core, id, owner,Some("测试.mp4")).await.unwrap();
    assert_eq!(info["frames"], 10);
    assert_eq!(info["durationMs"], 1000.0);
    assert_eq!(info, finish(&core, id, owner,Some("测试.mp4")).await.unwrap());
    assert!(load(&core, id, "other", None).is_err());
    let v = load(&core, id, owner, None).unwrap();
    let overview = page(
        &core,
        &v,
        &json!({"dedupe":true,"max_frames":8}),
        true,
        owner,
        2,
        999999,
    )
    .await
    .unwrap();
    assert_eq!(overview["samples"][0]["frame"], 2);
    assert_eq!(overview["samples"][1]["frame"], 7);
    assert_eq!(overview["samples"][1]["merged"], true);
    let mut p = json!({"start_ms":200,"end_ms":700,"crop":{"x":0,"y":0,"width":0.5,"height":1}});
    let mut ids = vec![];
    loop {
        let a = page(&core, &v, &p, false, owner, 2, 999999).await.unwrap();
        for (i, s) in a["samples"].as_array().unwrap().iter().enumerate() {
            let n = s["frame"].as_u64().unwrap();
            ids.push(n);
            let decoded = image::load_from_memory(
                &STANDARD.decode(a["images"][i].as_str().unwrap()).unwrap(),
            )
            .unwrap()
            .into_rgb8();
            assert_eq!(decoded.dimensions(), (80, 96));
            let [r, g, b] = decoded.get_pixel(40, 48).0;
            assert!(b < 30);
            assert_eq!(g > r, n == 4);
        }
        if a["cursor"].is_null() {
            break;
        }
        p["cursor"] = a["cursor"].clone();
        let mut changed = p.clone();
        changed["crop"]["x"] = json!(0.5);
        assert!(
            page(&core, &v, &changed, false, owner, 2, 999999)
                .await
                .is_err()
        );
        assert!(
            page(&core, &v, &p, false, "different", 2, 999999)
                .await
                .is_err()
        );
    }
    assert_eq!(ids, [2, 3, 4, 5, 6]);
    let input = json!({"start_ms":0,"end_ms":1000,"fps":5});
    let sampled = page(&core, &v, &input, false, owner, 16, 999999)
        .await
        .unwrap();
    assert_eq!(
        sampled["samples"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["frame"].as_u64().unwrap())
            .collect::<Vec<_>>(),
        [0, 2, 4, 6, 8]
    );
    let budget = sampled["images"][0].as_str().unwrap().len();
    let small = page(&core, &v, &input, false, owner, 16, budget)
        .await
        .unwrap();
    assert_eq!(small["imageCount"], 1);
    let mut next = input.clone();
    next["cursor"] = small["cursor"].clone();
    let following = page(&core, &v, &next, false, owner, 16, 999999)
        .await
        .unwrap();
    assert_eq!(following["samples"][0]["frame"], 2);
    next["cursor"] = json!("1.expired");
    assert!(
        page(&core, &v, &next, false, owner, 16, 999999)
            .await
            .is_err()
    );
    let two = page(&core, &v, &json!({"max_frames":2}), true, owner, 16, 999999)
        .await
        .unwrap();
    let reduced = page(
        &core,
        &v,
        &json!({"max_frames":4}),
        true,
        owner,
        16,
        two["imageBytesBase64"].as_u64().unwrap() as usize,
    )
    .await
    .unwrap();
    assert_eq!(reduced["samples"], two["samples"]);
    assert_eq!(reduced["decodedSelections"], 6);
    assert!(reduced["reduced"].is_string());
    let (clip, _, _) = v
        .clip(&core, &json!({"start_ms":300,"end_ms":600}))
        .await
        .unwrap();
    assert_eq!(decoder::probe(&core, &clip).await.unwrap().pts.len(), 3);
    assert!(decoder::probe(&core, b"bad").await.is_err());
    assert!(
        page(&core, &v, &json!({}), true, owner, 0, 9999)
            .await
            .is_err()
    );
    rpc(&core, "video.remove", &json!({"videoId":id}), None)
        .await
        .unwrap();
    assert!(load(&core, id, owner, None).is_err());
    drop(core);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[tokio::test]
async fn video_variable_rate_and_audio_track() {
    let root = env::temp_dir().join(new_id());
    let mut core = fixture::core(&root);
    core.program = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let fixture = |visual: bool| {
        let mut cmd = std::process::Command::new(core.program.join("tools/ffmpeg.exe"));
        cmd.args(["-v", "error", "-f", "lavfi", "-i", "sine=duration=0.7"]);
        if visual {
            cmd.args([
                "-f",
                "lavfi",
                "-i",
                "color=red:size=80x60:rate=10:duration=0.5",
                "-vf",
                "setpts=PTS+2*gte(N\\,2)",
                "-fps_mode",
                "vfr",
                "-c:v",
                "libx264",
                "-bf",
                "0",
                "-qp",
                "0",
            ]);
        }
        let out = cmd
            .args([
                // Offset the AAC encoder's 1024-sample priming delay. Otherwise
                // this fragmented MP4 muxer extends the initial video frame.
                "-af",
                "asetpts=PTS+1024",
                "-c:a",
                "aac",
                "-movflags",
                "frag_keyframe+empty_moov",
                "-f",
                "mp4",
                "pipe:1",
            ])
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    };
    assert!(decoder::probe(&core, &fixture(false)).await.is_err());
    let bytes = fixture(true);
    let index = decoder::probe(&core, &bytes).await.unwrap();
    assert!(index.audio);
    assert_eq!(index.pts, [0, 100000, 400000, 500000, 600000]);
    let v = Video {
        id: "vid_vfr".into(),
        sha: digest(&bytes),
        bytes,
        index,
    };
    let p = page(
        &core,
        &v,
        &json!({"start_ms":100,"end_ms":500}),
        false,
        "local",
        16,
        999999,
    )
    .await
    .unwrap();
    assert_eq!(p["samples"][0]["frame"], 1);
    assert_eq!(p["samples"][1]["timeMs"], 400.0);
    assert_eq!(p["imageCount"], 2);
    assert_eq!(p["hasAudio"], true);
    assert_eq!(p["audio"], "not_read");
    assert_eq!(p["transcript"], "not_provided");
    drop(core);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn audio_declarations_require_input_and_route(){
 let p=json!({"base_url":"https://example.org/v1"});
 for (a,expected) in [(json!(null),"unknown"),(json!([]),"unknown"),(json!(["video"]),"unsupported"),(json!(["audio",false]),"unknown"),(json!(["text","audio"]),"declared")]{
 let mut entry=json!({"modalities":{"input":a,"output":["audio"]}});
 assert_eq!(modality(&entry,"audio"),expected);
 assert!(!audio_route(&p,&entry));
 entry["native_endpoints"]=json!(["/v1/messages"]);
 assert_eq!(audio_route(&p,&entry),expected=="declared");
 }
}
#[cfg(windows)]
#[tokio::test]
async fn audio_decode_roundtrip(){
 let root=env::temp_dir().join(new_id());
 let mut core=fixture::core(&root);
 core.program=Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
 let samples=(0..88200).map(|i|if i%2==0{0.25}else{-0.5}).collect();
 let chunk=audio_contract::Chunk{first:0,format:audio_contract::Format{rate:44100,channels:2,layout:"stereo".into(),track:0,offset_us:0},samples};
 let wav=audio::wave(&chunk);
 let mut v=Video{id:"example".into(),sha:digest(&wav),index:audio::probe(&core,&wav).await.unwrap(),bytes:wav};
 assert!(v.audio_only());
 let c=audio::decode(&core,&v,&json!({"startMs":125,"endMs":375})).await.unwrap();
 assert_eq!((c.len(),c.first,c.format.channels),(11025,5513,2));
 assert!(c.samples[0]>0.24 && c.samples[1]< -0.49);
 assert!(audio::decode(&core,&v,&json!({"track":1})).await.is_err());
 assert!(audio::probe(&core,b"RIFF").await.is_err());
 v.index.audio=false;
 assert!(audio::decode(&core,&v,&json!({})).await.is_err());
 drop(core);fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[tokio::test]
async fn audio_video_offsets_and_rates() {
 let root=env::temp_dir().join(new_id());
 let mut core=fixture::core(&root);
 core.program=Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
 let path=root.join("tracks.mp4");
 assert!(std::process::Command::new(core.program.join("tools/ffmpeg.exe"))
 .args(["-v","error","-f","lavfi","-i","color=red:size=160x96:rate=25:duration=1",
 "-f","lavfi","-i","anullsrc=r=44100:cl=mono:d=1","-itsoffset","0.25","-f","lavfi","-i","sine=frequency=440:sample_rate=44100:duration=0.7",
 "-map","0:v","-map","1:a","-map","2:a","-ar:a:1","48000","-c:v","libx264","-c:a","aac"]).arg(&path).status().unwrap().success());
 let bytes=fs::read(path).unwrap();
 let v=Video{id:"offset".into(),sha:digest(&bytes),index:decoder::probe(&core,&bytes).await.unwrap(),bytes};
 let a=audio::analyze(&core,&v,&json!({})).await.unwrap();
 assert_eq!(a["measurements"]["silent"],true);
 let b=audio::decode(&core,&v,&json!({"track":1})).await.unwrap();
 assert_eq!(b.format.rate,48000);
 assert!(b.format.offset_us>200000);
 assert!((b.first as i64-(b.format.offset_us*48000/1000000)).abs()<=1);
 assert!(audio::decode(&core,&v,&json!({"track":1,"endMs":100})).await.is_err());
 assert!(b.samples[14400..].iter().any(|x|x.abs()>0.01));
 drop(core);fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[tokio::test]
async fn audio_leads_picture_and_compressed_files() {
 let root=env::temp_dir().join(new_id());
 let mut core=fixture::core(&root);
 core.program=Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
 for ext in ["flac","mp3","mp4"]{
 let path=root.join(format!("fixture.{ext}"));
 let mut cmd=std::process::Command::new(core.program.join("tools/ffmpeg.exe"));
 cmd.args(["-v","error","-f","lavfi","-i","sine=frequency=440:sample_rate=44100:duration=1"]);
 if ext=="mp4" {cmd.args(["-itsoffset","0.2","-f","lavfi","-i","color=red:size=160x96:rate=25:duration=0.8","-fps_mode","passthrough","-c:v","libx264","-c:a","aac"]);}
 assert!(cmd.arg(&path).status().unwrap().success());
 let bytes=fs::read(path).unwrap();
 let index=if ext=="mp4" {decoder::probe(&core,&bytes).await.unwrap()} else {audio::probe(&core,&bytes).await.unwrap()};
 if ext=="mp4" {assert_eq!(index.pts[0],200000);}
 let v=Video{id:"clip".into(),sha:digest(&bytes),bytes,index};
 let data=audio::analyze(&core,&v,&json!({"startMs":125,"endMs":375})).await.unwrap();
 assert_eq!(data["frames"],11025);
 assert!(!data["measurements"]["events"].as_array().unwrap().iter().any(|e|e["kind"]=="onset"));
 }
 drop(core);fs::remove_dir_all(root).unwrap();
}
