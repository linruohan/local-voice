pub(super) fn has_particle_edge(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let last = chars.next_back().unwrap_or(first);
    is_particle(first) || is_particle(last)
}

pub(super) fn is_particle(ch: char) -> bool {
    matches!(
        ch,
        '的' | '得'
            | '地'
            | '着'
            | '了'
            | '过'
            | '吗'
            | '呢'
            | '吧'
            | '啊'
            | '呀'
            | '哦'
            | '嗯'
            | '嘛'
    )
}

pub(super) fn is_function_word(value: &str) -> bool {
    matches!(
        value,
        "的" | "了"
            | "是"
            | "在"
            | "和"
            | "与"
            | "或"
            | "就"
            | "都"
            | "也"
            | "还"
            | "很"
            | "不"
            | "没"
            | "这"
            | "那"
            | "我"
            | "你"
            | "他"
            | "她"
            | "它"
            | "们"
            | "个"
            | "着"
            | "过"
            | "把"
            | "被"
            | "让"
            | "给"
            | "对"
            | "从"
            | "到"
            | "上"
            | "下"
            | "里"
            | "中"
            | "啊"
            | "吧"
            | "呢"
            | "吗"
            | "呀"
            | "哦"
            | "嗯"
            | "the"
            | "a"
            | "an"
            | "to"
            | "of"
            | "in"
            | "on"
            | "for"
            | "and"
            | "or"
            | "is"
            | "are"
            | "was"
            | "be"
    )
}
