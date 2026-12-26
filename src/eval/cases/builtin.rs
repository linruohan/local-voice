use super::super::Case;

pub fn builtin_cases() -> Vec<Case> {
    vec![
        case("百分之七十六", "76%", false, false, false),
        case("三点开会", "3点开会。", false, false, false),
        case("H T M L 页面", "HTML 页面。", false, false, false),
        case(
            "明天开会，不对，后天开会。",
            "后天开会。",
            false,
            true,
            false,
        ),
        case(
            "明天开会，不对，明天9点开会。",
            "明天9点开会。",
            false,
            true,
            false,
        ),
        case("呃，今天开会", "今天开会。", false, false, true),
        case(
            "不要取消今天的会议。",
            "不要取消今天的会议。",
            true,
            true,
            false,
        ),
        case("周三不对称", "周三不对称。", true, true, false),
        case(
            "今天会议预算1000元，张三承担300元。",
            "今天会议预算1000元，张三承担300元。",
            true,
            true,
            false,
        ),
        case("千万小心", "千万小心。", true, false, false),
        case("万一失败", "万一失败。", true, false, false),
        case("那个文件还在桌上", "那个文件还在桌上。", true, false, true),
        case("就是说服他留下来", "就是说服他留下来。", true, false, true),
        case("请保留原文", "请保留原文。", true, true, false),
        case("瑞迪思服务", "瑞迪思服务。", true, false, false),
        case(
            "明天开会不对，后天开会。",
            "明天开会不对，后天开会。",
            true,
            false,
            false,
        ),
    ]
}

fn case(
    raw: &str,
    expected: &str,
    negative: bool,
    speech_repair: bool,
    remove_fillers: bool,
) -> Case {
    Case {
        raw: raw.to_string(),
        expected: expected.to_string(),
        negative,
        speech_repair,
        remove_fillers,
    }
}
