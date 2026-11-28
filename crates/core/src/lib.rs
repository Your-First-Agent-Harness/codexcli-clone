//! harness-rs 核心引擎库(Day 1 骨架)。
//!
//! 对标 openai/codex 的 `codex-rs/core`(研究 pin rust-v0.172.0),
//! 独立净室实现。后续按路线图在此生长:
//! D4 config、D5 client、D6-D8 thread/turn/Op、D9 tools、D13 sandbox、D15 apply_patch、D17 rollout。

/// Day 1 热身函数:验证 workspace 内跨 crate 调用与测试链路。
pub fn add(left: i64, right: i64) -> i64 {
    left + right
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_works() {
        assert_eq!(add(2, 3), 5);
        assert_eq!(add(-1, 1), 0);
    }
}
