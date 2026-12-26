use super::*;

fn check(spoken: &str, written: &str) {
    assert_eq!(to_arabic(spoken, false), written, "{spoken}");
}

#[test]
fn whole_numbers_and_units() {
    check("一百零三", "103");
    check("三千五百", "3500");
    check("还有十五个文件", "还有15个文件");
    check("十二", "12");
    check("三千五百万元", "3500万元");
    check("十二亿", "12亿");
    check("一万二千元", "12000元");
    check("一万", "10000");
    check("十万", "10万");
    check("一亿", "1亿");
}

#[test]
fn percents_addresses_clocks_dates() {
    check("百分之七十六", "76%");
    check("百分之百", "100%");
    check("增长了百分之七十六点五", "增长了76.5%");
    check("一九二点一六八点一点一", "192.168.1.1");
    check("二十六点五度", "26.5度");
    check("一点五倍", "1.5倍");
    check("三点五", "3.5");
    check("一点五", "1.5");
    check("下午三点半开会", "下午3点半开会");
    check("我们下午三点开会", "我们下午3点开会");
    check("明天九点钟", "明天9点钟");
    check("十点整出发", "10点整出发");
    check("一点事", "一点事");
    check("二〇二六年十月三号", "2026年10月3号");
}

#[test]
fn phone_aliases_and_spaced_digits() {
    check(
        "我的手机号是幺三八零零幺三八零零零",
        "我的手机号是13800138000",
    );
    check(
        "服务器地址是幺九二点幺六八点幺点幺",
        "服务器地址是192.168.1.1",
    );
    check("工号是幺零零八六", "工号是10086");
    check("幺点五倍", "1.5倍");
    check("洞幺", "01");
    check("三 四 五 六 九", "34569");
    check("三四 五六 九", "34569");
    check("验证码是 三 四 五 六 九", "验证码是 34569");
    check("幺 九 二 点 幺 六 八 点 幺 点 幺", "192.168.1.1");
    check("一 二", "一 二");
    check("百 度 一 下", "百 度 一 下");
    check("房间号是三零五", "房间号是305");
    check("一三八〇〇一三八〇〇〇", "13800138000");
}

#[test]
fn keeps_idioms_and_approximations() {
    check("一共五", "一共五");
    check("第 三 个", "第 三 个");
    check("还有三", "还有三");
    for text in ["黑洞洞的天", "山洞里", "幺妹来了", "漏洞百出"] {
        check(text, text);
    }
    for text in [
        "一五一十说清楚",
        "三三两两的人",
        "一二线城市的差别",
        "十分重要",
        "千万小心",
        "万一失败",
        "十全十美",
        "两个人",
        "一点事",
        "一点零碎",
        "三分之二的进度",
        "百八十块",
        "三三两两",
        "几十个人",
        "好几十个",
        "跑十几秒",
        "二十几岁",
        "一百多位",
        "一千多块",
        "三百来人",
        "十余年",
        "十多万",
    ] {
        check(text, text);
    }
    check("百分之九十九 percent", "99%");
    check("百分之九十九 percent 的几率", "99% 的几率");
    check("百分之九十九点五percent", "99.5%");
}

#[test]
fn operators_need_numbers_on_both_sides() {
    assert_eq!(to_arabic("一百加三等于一百零三", false), "100加三等于103");
    assert_eq!(to_arabic("一百加三等于一百零三", true), "100+3=103");
    assert_eq!(to_arabic("三乘二等于六", true), "3×2=6");
    assert_eq!(to_arabic("十除以二等于五", true), "10÷2=5");
    assert_eq!(to_arabic("一百加上三十", true), "100+30");
    assert_eq!(to_arabic("二十三减七不等于十六", true), "23-7≠16");
    assert_eq!(to_arabic("减去十二", true), "减去12");
    assert_eq!(to_arabic("三个人加两个人", true), "三个人加两个人");
    assert_eq!(to_arabic("我加上一句", true), "我加上一句");
    assert_eq!(to_arabic("", true), "");
    assert_eq!(to_arabic("hello", true), "hello");
    assert_eq!(to_arabic("今天天气很好", true), "今天天气很好");
}
