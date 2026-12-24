//! 用真实模型看效果：同一个故事，讲得清楚和讲得拖沓各练一场。需要模型服务，因此默认跳过：
//!
//! `BIGV_MODEL_URL=http://127.0.0.1:8080/v1 BIGV_MODEL=<模型名> BIGV_MODEL_KEY=<密钥>`
//! `cargo test -p bigv-core --test real_model -- --ignored --nocapture --test-threads 1`
//!
//! 断言只检查大方向；是否自然、有没有用，要看打印出来的内容。

use bigv_core::config::default_config;
use bigv_core::engine::{Job, LiveEngine, Mode};
use bigv_core::memory::empty_memory;
use bigv_core::prompter::DirectionKind;
use bigv_core::provider::{ProviderConfig, generate_json};
use bigv_core::transcript::{InteractionKind, Reaction, Source};
use std::time::{Duration, Instant};

const T0: u64 = 1_700_000_000_000;
/// 假定模型这么久答完；真实耗时另外打印。
const LATENCY_MS: u64 = 3_000;

const CLEAR: [&str; 9] = [
    "大家晚上好，先问你们一个问题，有没有人半夜被锁在自己家门外过？",
    "我昨晚就是。十一点下楼扔垃圾，穿着睡衣和一只拖鞋，门在背后咔哒一声关上了。",
    "手机在屋里，钥匙也在屋里，锅里还煮着面。",
    "我敲隔壁的门，开门的是一个从没说过话的大爷，他看了我三秒，转身拿出一根晾衣杆。",
    "你们猜他要拿晾衣杆干什么？",
    "他从他家阳台伸过来，一下就把我家厨房的窗户勾开了，熟练得让我害怕。",
    "我问他怎么会这个，他说，上一个租客每个月都要锁一次。",
    "最后面糊了，但大爷请我吃了一碗他煮的，比我的好吃多了。",
    "所以我现在有了一个习惯，扔垃圾之前先摸口袋。你们出门前必做的一件事是什么？",
];

const DULL: [&str; 9] = [
    "嗯大家晚上好，那个，今天呢，我想想说点什么，等一下啊。",
    "就是昨天吧，也不是昨天，反正就是最近，有一件事，也没什么特别的。",
    "那个垃圾嘛，就是要扔的，我们小区的垃圾桶在楼下，是绿色的，还有一个是灰色的。",
    "然后我就下楼了，下楼呢，就是走下去的，因为电梯，电梯其实也可以坐，但是我就走下去了。",
    "垃圾桶那边呢，我刚才说了，有一个绿色的，有一个灰色的，对。",
    "嗯，然后，怎么说呢，反正就是那样，就是扔了嘛。",
    "扔完了之后就回来了，回来的时候，嗯，等我喝口水。",
    "刚才说到哪了，哦对，扔垃圾，就是垃圾桶，绿色的那个。",
    "反正后来就进去了，也没什么，就是这样，嗯。",
];

struct Outcome {
    messages: usize,
    interest: Vec<u8>,
}

fn provider() -> ProviderConfig {
    let read = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("缺少环境变量 {name}"));
    ProviderConfig {
        base_url: read("BIGV_MODEL_URL"),
        api_key: std::env::var("BIGV_MODEL_KEY").unwrap_or_else(|_| "none".into()),
        model: read("BIGV_MODEL"),
        ..ProviderConfig::default()
    }
}

fn ask(job: Job, kind: &str) -> Result<String, String> {
    let started = Instant::now();
    let result = generate_json(
        provider(),
        job.system,
        job.prompt,
        Duration::from_secs(1_200),
    );
    println!("    （{kind} {:.0} 秒）", started.elapsed().as_secs_f32());
    match (result.content, result.error) {
        (Some(content), _) => Ok(content),
        (None, error) => Err(format!("{error:?}")),
    }
}

/// 按真实节奏讲完，打印现场，并返回反应和投入程度。
fn practise(engine: &mut LiveEngine, story: &[&str], start: u64) -> Outcome {
    let mut now = start;
    let mut shown = 0;
    engine.start(Mode::Practice, now);
    let mut advance = |engine: &mut LiveEngine, now: &mut u64, seconds: u64| {
        for _ in 0..seconds {
            *now += 1_000;
            engine.tick(*now);
            for job in engine.take_jobs() {
                let id = job.id;
                let result = ask(job, "观众");
                engine.finish(id, result, *now + LATENCY_MS);
            }
            for line in engine.lines().iter().filter(|line| line.id > shown) {
                let who = if line.source.is_host() {
                    "主播"
                } else {
                    &line.name
                };
                println!("[{:>3}s] {who}：{}", line.at / 1_000, line.text);
            }
            shown = engine.lines().last().map_or(shown, |line| line.id);
        }
        if let Some(error) = engine.audience_error() {
            println!("    观众请求失败：{error}");
        }
    };
    for sentence in story {
        advance(engine, &mut now, 10);
        engine.submit_host(Source::Voice, sentence, now);
    }
    advance(engine, &mut now, 14);

    let id = engine.end(now).expect("有内容就有记录");
    let practice = engine.practices().iter().find(|it| it.id == id).unwrap();
    let outcome = Outcome {
        messages: practice
            .lines
            .iter()
            .filter(|it| !it.source.is_host())
            .count(),
        interest: practice.interest.iter().map(|(_, value)| *value).collect(),
    };
    println!(
        "== 反应 {} 条，投入程度 {:?}\n",
        outcome.messages, outcome.interest
    );
    outcome
}

fn analyse(engine: &mut LiveEngine, now: u64) {
    for job in engine.take_jobs() {
        let id = job.id;
        let result = ask(job, "分析");
        engine.finish(id, result, now);
    }
    let practice = &engine.practices()[0];
    match &practice.analysis {
        None => println!("分析失败：{:?}", engine.analysis_state(practice.id)),
        Some(analysis) => println!("{analysis:#?}"),
    }
}

#[test]
#[ignore = "需要真实模型"]
fn a_clear_story_holds_the_audience_better_than_a_dull_one() {
    let mut engine = LiveEngine::new(default_config(), empty_memory(), vec![], true, T0);
    println!("—— 拖沓 ——");
    let dull = practise(&mut engine, &DULL, T0);
    analyse(&mut engine, T0 + 500_000);
    println!("—— 清楚 ——");
    let clear = practise(&mut engine, &CLEAR, T0 + 1_000_000);
    analyse(&mut engine, T0 + 1_500_000);

    let end = |outcome: &Outcome| *outcome.interest.last().expect("观众至少反应过一轮");
    assert!(end(&clear) > end(&dull), "讲得清楚时，观众最后应当更投入");
    assert!(clear.messages > dull.messages, "讲得拖沓时，弹幕应当更少");
}

/// 直播时的提词：有人提问、讲了一段、冷场，各看一次给出的方向。
#[test]
#[ignore = "需要真实模型"]
fn the_prompter_follows_the_audience_and_the_story() {
    let mut engine = LiveEngine::new(default_config(), empty_memory(), vec![], true, T0);
    engine.start(Mode::Live, T0);
    let mut now = T0;
    let mut check = |engine: &mut LiveEngine, what: &str, seconds: u64| {
        println!("—— {what} ——");
        for _ in 0..seconds {
            now += 1_000;
            engine.tick(now);
            for job in engine.take_jobs() {
                let id = job.id;
                let result = ask(job, "提词");
                engine.finish(id, result, now);
            }
        }
        let prompter = engine.prompter();
        assert_eq!(prompter.error, None);
        for direction in &prompter.board.directions {
            println!(
                "{:?}〔{}〕{}",
                direction.kind, direction.about, direction.say
            );
        }
        assert!(!prompter.board.directions.is_empty());
        now
    };

    engine.submit_host(Source::Voice, CLEAR[1], T0);
    engine.submit_host(Source::Voice, CLEAR[2], T0);
    let now = check(&mut engine, "讲了一段", 12);
    engine.submit_reaction(
        Reaction {
            name: "观众甲".into(),
            kind: InteractionKind::Danmaku,
            text: "那锅里的面后来怎么样了".into(),
            amount: None,
        },
        now,
    );
    check(&mut engine, "有人提问", 12);
    assert_eq!(
        engine.prompter().board.directions[0].kind,
        DirectionKind::Reply,
        "有人提问时先回应"
    );
    check(&mut engine, "冷场", 40);
}
