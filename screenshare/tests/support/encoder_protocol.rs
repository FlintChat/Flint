use super::*;

fn args(name: &str, codec: Codec, device: Option<&str>) -> Vec<String> {
    encoder_command(name, codec, 1280, 720, 30, 180_000, device)
        .as_std()
        .get_args()
        .map(|s| s.to_str().unwrap().to_string())
        .collect()
}

fn values<'a>(args: &'a [String], key: &str) -> Vec<&'a str> {
    args.windows(2)
        .filter(|pair| pair[0] == key)
        .map(|pair| pair[1].as_str())
        .collect()
}

#[test]
fn raw_input_is_isolated_from_output_options_and_limits_buffer_growth() {
    let a = args("h264_nvenc", Codec::H264, None);
    assert_eq!(values(&a, "-i"), ["pipe:0"]);
    let boundary = a.iter().position(|arg| arg == "-i").unwrap();
    let input = &a[..boundary];
    let output = &a[boundary + 2..];
    assert_eq!(values(input, "-f"), ["rawvideo"]);
    assert_eq!(values(input, "-pixel_format"), ["yuv420p"]);
    assert_eq!(values(input, "-video_size"), ["1280x720"]);
    assert_eq!(values(input, "-framerate"), ["30"]);
    assert_eq!(values(output, "-f"), ["h264"]);
    for key in [
        "-pixel_format",
        "-video_size",
        "-framerate",
        "-probesize",
        "-analyzeduration",
    ] {
        assert!(
            !output.iter().any(|arg| arg == key),
            "input flag {key} after pipe:0"
        );
    }
    for key in [
        "-c:v",
        "-b:v",
        "-maxrate",
        "-bufsize",
        "-g",
        "-bf",
        "-zerolatency",
        "-profile:v",
        "-bsf:v",
        "-flush_packets",
    ] {
        assert!(
            !input.iter().any(|arg| arg == key),
            "output flag {key} before -i"
        );
    }
    assert_eq!(values(output, "-c:v"), ["h264_nvenc"]);
    assert_eq!(values(output, "-b:v"), ["180000"]);
    assert_eq!(values(output, "-maxrate"), ["180000"]);
    assert_eq!(values(output, "-bufsize"), ["100000"]);
    assert_eq!(values(output, "-g"), ["30"]);
    assert_eq!(values(output, "-bf"), ["0"]);
    assert_eq!(values(output, "-zerolatency"), ["1"]);
    assert_eq!(values(output, "-profile:v"), ["baseline"]);
    assert_eq!(
        values(output, "-bsf:v"),
        ["filter_units=remove_types=9,h264_metadata=aud=insert"]
    );
    assert_eq!(a.last().unwrap(), "pipe:1");
}

#[test]
fn vaapi_render_node_is_one_argument_and_never_used_for_other_backends() {
    let device = "/dev/dri/test node";
    let a = args("h264_vaapi", Codec::H264, Some(device));
    assert_eq!(values(&a, "-vaapi_device"), [device]);
    assert_eq!(values(&a, "-vf"), ["format=nv12,hwupload"]);
    assert_eq!(values(&a, "-profile:v"), ["constrained_baseline"]);
    assert_eq!(
        values(&args("h264_vaapi", Codec::H264, None), "-vaapi_device"),
        ["/dev/dri/renderD128"]
    );
    let intel = args("hevc_qsv", Codec::Hevc, Some(device));
    assert!(values(&intel, "-vaapi_device").is_empty());
    assert_eq!(values(&intel, "-look_ahead"), ["0"]);
    assert_eq!(values(&intel, "-async_depth"), ["1"]);
    assert_eq!(values(&intel, "-aud"), ["1"]);
    assert!(values(&intel, "-bsf:v").is_empty());
}

#[test]
fn amd_bitstream_requirements_are_specific_to_the_selected_codec() {
    let hevc = args("hevc_amf", Codec::Hevc, None);
    assert_eq!(values(&hevc, "-f"), ["rawvideo", "hevc"]);
    assert_eq!(values(&hevc, "-aud"), ["1"]);
    assert!(values(&hevc, "-bsf:v").is_empty());
    assert!(values(&hevc, "-profile:v").is_empty());
    let av1 = args("av1_amf", Codec::Av1, None);
    assert_eq!(values(&av1, "-f"), ["rawvideo", "ivf"]);
    assert_eq!(values(&av1, "-header_insertion_mode"), ["gop"]);
    assert!(values(&av1, "-aud").is_empty());
    assert!(values(&av1, "-bsf:v").is_empty());
    let avc = args("h264_amf", Codec::H264, None);
    assert_eq!(values(&avc, "-profile:v"), ["constrained_baseline"]);
    assert!(values(&avc, "-header_insertion_mode").is_empty());
}

fn ivf_header(size: u16) -> Vec<u8> {
    let mut bytes = vec![0; usize::from(size).max(32)];
    bytes[..4].copy_from_slice(b"DKIF");
    bytes[6..8].copy_from_slice(&size.to_le_bytes());
    bytes[8..12].copy_from_slice(b"AV01");
    bytes
}

#[test]
fn extended_ivf_header_and_two_timestamps_survive_every_split() {
    let mut stream = ivf_header(64);
    let first = [0x0a, 1, 0x55, 0x32, 1, 0x44];
    let second = [0x32, 1, 0x22];
    for (timestamp, bytes) in [(31_u64, &first[..]), (65537, &second[..])] {
        stream.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        stream.extend_from_slice(&timestamp.to_le_bytes());
        stream.extend_from_slice(bytes);
    }
    for i in 0..=stream.len() {
        let mut parser = Ivf::default();
        let mut frames = parser.push(&stream[..i]).unwrap();
        frames.extend(parser.push(&stream[i..]).unwrap());
        assert_eq!(frames, [first.to_vec(), second.to_vec()], "split {i}");
        assert!(is_keyframe(&frames[0], Codec::Av1));
        assert!(!is_keyframe(&frames[1], Codec::Av1));
        assert!(parser.push(&[]).unwrap().is_empty());
    }
}

#[test]
fn ivf_rejects_bad_version_codec_and_lengths_before_waiting_for_payload() {
    for index in [4, 5, 8, 11] {
        let mut header = ivf_header(32);
        header[index] ^= 1;
        assert_eq!(
            Ivf::default().push(&header).unwrap_err(),
            "Invalid AV1 encoder header."
        );
    }
    for length in [31, 1025] {
        assert_eq!(
            Ivf::default().push(&ivf_header(length)).unwrap_err(),
            "Invalid AV1 encoder header size."
        );
    }
    for length in [0_u32, 32 * 1024 * 1024 + 1, u32::MAX] {
        let mut bytes = ivf_header(1024);
        bytes.extend_from_slice(&length.to_le_bytes());
        bytes.extend_from_slice(&[0; 8]);
        assert_eq!(
            Ivf::default().push(&bytes).unwrap_err(),
            "Invalid AV1 frame size."
        );
    }
}

#[test]
fn av1_rejects_truncated_headers_and_unterminated_obu_lengths_after_a_valid_picture() {
    let unit = [0x0e, 0, 1, 7, 0x1a, 1, 1];
    assert!(is_keyframe(&unit, Codec::Av1));
    for trailer in [
        &[0x80][..],
        &[0x01],
        &[0x0e],
        &[0x08],
        &[0x0a],
        &[0x0a, 0x82],
        &[0x0a, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80, 0x80],
    ] {
        assert!(!is_keyframe(&[&unit[..], trailer].concat(), Codec::Av1));
    }
}

#[test]
fn hevc_and_avc_random_access_types_are_not_interchangeable() {
    for kind in 0u8..=63 {
        let unit = [0, 0, 1, kind << 1, 1, 5];
        assert_eq!(is_keyframe(&unit, Codec::Hevc), (16..=21).contains(&kind));
    }
    for kind in 0u8..=31 {
        assert_eq!(
            is_keyframe(&[0, 0, 0, 1, kind, 0x20], Codec::H264),
            kind == 5
        );
    }
}

#[test]
fn restart_boundaries_cover_warmup_and_rate_only_recovery() {
    let key = Duration::from_millis(1100);
    for (age, expected) in [(299, false), (300, true)] {
        assert_eq!(
            restart_due(true, false, Duration::from_millis(age), key),
            expected
        );
    }
    for (age, expected) in [(1999, false), (2000, true)] {
        assert_eq!(
            restart_due(false, true, Duration::from_millis(age), Duration::ZERO),
            expected
        );
    }
}

#[cfg(feature = "synthetic-media-tests")]
#[tokio::test]
async fn software_h264_access_unit_decodes_to_the_supplied_luma_plane() {
    // Disable software lookahead so the next delimiter arrives before EOF.
    // The production stream pump must return the first complete frame while live.
    let mut pixels = vec![70; 32 * 32];
    pixels.resize(32 * 32 * 3 / 2, 128);
    let cancel = CancellationToken::new();
    let mut cmd = tokio::process::Command::from(crate::process::command("ffmpeg"));
    cmd.args([
        "-nostdin",
        "-v",
        "error",
        "-probesize",
        "32",
        "-analyzeduration",
        "0",
        "-f",
        "rawvideo",
        "-pixel_format",
        "yuv420p",
        "-video_size",
        "32x32",
        "-framerate",
        "1",
        "-i",
        "pipe:0",
        "-an",
        "-c:v",
        "libx264",
        "-g",
        "1",
        "-tune",
        "zerolatency",
        "-threads",
        "1",
        "-bsf:v",
        "h264_metadata=aud=insert",
        "-flush_packets",
        "1",
        "-f",
        "h264",
        "pipe:1",
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .kill_on_drop(true);
    let (mut encoder, packet) = start_stream(cmd, Codec::H264, &pixels, &cancel)
        .await
        .expect("FFmpeg software encoder must produce a key frame");
    cancel.cancel();
    tokio::time::timeout(Duration::from_secs(5), encoder.child.wait())
        .await
        .expect("encoder should close on pipe shutdown")
        .unwrap();
    let mut decoder = tokio::process::Command::from(crate::process::command("ffmpeg"));
    let mut child = decoder
        .args([
            "-v",
            "error",
            "-nostdin",
            "-threads",
            "1",
            "-f",
            "h264",
            "-i",
            "pipe:0",
            "-frames:v",
            "1",
            "-threads",
            "1",
            "-pix_fmt",
            "yuv420p",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&packet)
        .await
        .unwrap();
    let output = tokio::time::timeout(Duration::from_secs(5), child.wait_with_output())
        .await
        .unwrap()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout.len(), pixels.len());
    assert!(output
        .stdout
        .iter()
        .zip(pixels.iter())
        .all(|(sample, expected)| sample.abs_diff(*expected) <= 3));
}

#[cfg(feature = "synthetic-media-tests")]
#[tokio::test]
async fn unsupported_encoder_does_not_publish_a_running_stream() {
    let stop = CancellationToken::new();
    let pixels = vec![128; 32 * 32 * 3 / 2];
    let running = launch(
        "flint_no_such_encoder",
        Codec::H264,
        32,
        32,
        1,
        100_000,
        &pixels,
        &stop,
        None,
    )
    .await;
    stop.cancel();
    assert!(running.is_none());
}
