# Retro Patch Utility

레트로 게임 패치 제작기와 로컬 적용기가 함께 사용할 수 있는 이진 패치 라이브러리입니다. 현재는 BPS1 생성·검사·적용과 동작 통계를 제공합니다.

라이브러리는 게임 파일이나 디스크 이미지를 알지 못합니다. 호출자가 입력 크기와 작업량 제한을 정하고, 원본·결과의 작품별 SHA-256과 배포 범위를 별도로 관리합니다.

```rust
use retro_patch_utility::bps::{BpsLimits, apply_patch, create_patch};

let source = b"original bytes";
let target = b"localized bytes";
let patch = create_patch(source, target, b"")?;
let limits = BpsLimits::new(1 << 20, 1 << 20, 1 << 20, 64 << 10, 100_000);
let applied = apply_patch(source, &patch, limits)?;
assert_eq!(applied.target, target);
# Ok::<(), anyhow::Error>(())
```

## 확인

```sh
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
```

원본·결과 ROM이나 디스크 이미지와 생성된 패치 파일은 이 저장소에 포함하지 않습니다.
