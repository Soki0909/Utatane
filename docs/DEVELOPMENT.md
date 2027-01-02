# 開発

設計の理由は [DESIGN.md](DESIGN.md)、重さの上限と記録は [BUDGET.md](BUDGET.md)。

## 原則

1. **プロセスは 1 つ、履歴は 1 か所。** 端末、HTTP、WebSocket、画面の配信を 1 プロセスで担う。出力は上限付きのリングに 1 部だけ持ち、閲覧側は位置だけを持つ。遅いスマホがいても溜め込まず、読み飛ばして描き直す。
2. **見ていないものは持たない。** 画面にない端末は捨てる。ページが裏に回って 15 秒たつと、端末も接続も捨てる。
3. **待っているエージェントは眠らせる。** 会話は CLI 自身のファイルに残るので、プロセスを終了し、開くときに戻す。
4. **機能の追加は実測とセットにする。** 重さを悪化させる機能は、その分の価値を説明できるときだけ入れる。

## 動かす

    cargo build --release
    target/release/utatane.exe --port 18801 --data <一時フォルダ>

コンソールを持たないアプリなので、起動時に出る URL は、出力をリダイレクトすると読める。`--data` を付けないと、使用中のデータ（`%LOCALAPPDATA%\utatane`）に触れる。

| 引数 | 既定 | 内容 |
|---|---|---|
| `--port` | 18800 | 待受のポート。`127.0.0.1` だけ |
| `--data` | `%LOCALAPPDATA%\utatane` | データの置き場所 |
| `--idle-s` | 1800 | 休眠までの秒数。0 で無効 |
| `--low-mb` | 1500 | 空きメモリがこれを切ると、放置の長いものから休眠する。0 で無効 |
| `--ring-kb` | 1024 | 1 セッションが持つ出力の上限 |
| `--allow-host` | | 受け付けるホスト名を足す。Tailscale の自分の名前は、足さなくても通る |
| `--tray` | | 0 で、通知領域のアイコンと PC の通知を出さない |

起こしただけで何も頼まなかった会話は、2 分で休眠に戻る。

## 確かめる

    cargo test --release
    python bench/budget.py                       # 上限を超えたら失敗。結果は BUDGET.md へ
    python bench/core.py [--claude]              # 動作確認（--claude は短い質問を 1 回送る）
    python bench/free_output.py                   # 端末の出力の解放と、起動途中で終了したときの配送（作り物の Claude を使う）
    python bench/suspend.py                       # PC の停止から戻った直後の自動休眠（作り物の Claude を使う）
    python bench/quiet.py                         # 中身のない画面更新だけを送る会話の休眠（作り物の Claude を使う）
    python bench/mcp.py                          # MCP の窓口
    python bench/trust.py                        # 未知のフォルダで「信頼するか」に勝手に答えないこと
    python bench/startup.py                      # 起動時の質問、その許可、Codex の更新（作り物の Codex を使う。約 6 分）
    python bench/now.py                          # 作業中の送信、裏の作業が残るときの配送と予約（作り物の Claude と Codex を使う。約 3 分）
    python bench/ci_wait.py                      # PR の検査の成否、期限、取り消しと復元、再起動（作り物の gh と Claude）
    python bench/repeat.py                       # 繰り返しの取りこぼし、重なり、失敗、取り消しと復元、再起動
    python bench/hire.py                         # エージェントが頼んだセッションの順番待ち、枠の数え方、予約の取り消し（作り物の Claude を使う。約 3 分）
    python bench/agy_fake.py                     # Antigravity の失敗、途中終了、裏の作業、起動時の質問（偽物を使う）
    pwsh bench/install.ps1                       # 反映の道具（写しで試す。元の版に戻ることも）
    node bench/ui.cjs <画像の出力先>               # 画面（作り物の会話だけを使う）
    node bench/shots.cjs                         # README の画像を撮り直す（同上）
    python tools/readme/figures.py               # README の図を描き直す（下の「README の図」）

次は 3 つの CLI に短い質問を送る。信頼済みのフォルダを渡す。

    python bench/agents.py <フォルダ>             # 状態、休眠、再開
    python bench/lifecycle.py <フォルダ>          # クラッシュ、再起動、自動休眠
    python bench/work.py <フォルダ>               # 予約、残り枠、AI の道具
    python bench/now_live.py <フォルダ>           # 作業中に送った文を、途中で読むか
    python bench/across.py <フォルダ>             # 別の Project での開始の順番待ち、開始、報告、会話の読み取り、予約の取り消し
    python bench/places.py <フォルダ>             # 仕事を終えたら枠が空き、次が始まるか
    python bench/choose.py <フォルダ> [claude,codex,agy]  # 「うたたねで」などの言い方ごとに、選ぶ道具
    python bench/agy.py <フォルダ> [tools]        # Antigravity への送信（拒否だけを押す）
    python bench/asks.py <フォルダ>               # 承認の確認（拒否だけを押す）
    python bench/past.py <フォルダ>               # Utatane の外で始めた会話の一覧と再開
    python bench/look.py <フォルダ>               # 早めの再休眠と、作業中の数え方

`ui.cjs` と `shots.cjs` は、`NODE_PATH` に playwright-core を置いたフォルダを指定する。`page.goto` だけが時間切れになるときは、Windows のプロキシの自動検出で Edge が止まっていることがある（`--no-proxy-server` を付けて Edge を起動すると分かる）。

## 打鍵と PC の混雑

`bench/budget.py` は、検査の前後と打鍵計測中のシステム CPU 使用率、空きメモリを表示する。CPU 80% 以上か空き 1,500 MiB 未満なら混雑の印を付ける。印は観測値であり、既存の合否条件には使わない。

CPU を使い切る条件で比較するときは、同じビルドで `python bench/budget.py --typing-load baseline`、`--typing-load priority`、`--typing-load weight` を実行する。`priority` は検査用のコアを Above Normal にし、`weight` は検査で起動する負荷プロセスだけを重み 3 の Job Object に入れる。各条件で打鍵 p95 と、同じ計測区間の負荷プロセスの CPU 秒数・経過時間を記録する。CPU の設定変更を採用するかは、打鍵だけでなく負荷側の処理時間への影響を測って決める。[Windows のプロセス優先度](https://learn.microsoft.com/en-us/windows/win32/procthread/scheduling-priorities) [Job Object の CPU 重み](https://learn.microsoft.com/en-us/windows/win32/api/winnt/ns-winnt-jobobject_cpu_rate_control_information)

## README の図

図は `tools/readme` が描き、`docs/readme` に SVG で置く。SVG は手で直さない。`README.md` を直したら、`README-text.md` も合わせて直す。

- 世界観はアイコンから取った。翼が `>`、止まり木が `_`。琥珀は止まり木と明かり、灯った窓 1 つが 1 MB。ライトは昼、ダークは夜。
- `scenes.py` の台本に、鳥が何をするかを書く。1 つの図は 1 つの長さで繰り返し、始まりの姿に戻る。最初のコマが、動きを減らす設定の人に見せる静止画になる。
- 必要なもの: fontTools、Pillow、M PLUS Rounded 1c（SIL Open Font License。置き場所は `UTATANE_FONTS`）。題字は輪郭にして埋め込むので、見る人にフォントは要らない。
- スマホの画面と最初の手順の図は、`docs/images` のスクリーンショットを埋め込む。`shots.cjs` で撮り直したら、図も描き直す。
- 図の名前や代替文を変えたら、`draw-readme` の `picture.mjs rebuild` で `README.md` を更新する。

## 反映する

    install.cmd                                  # ビルドして反映（Utatane の外から）
    pwsh install.ps1 -Later                      # 全員の手が空いたら反映（Utatane の中からでも可）
    node tools/icons.cjs                         # assets/icon.svg から全アイコンを作り直す

## データ（`%LOCALAPPDATA%\utatane`）

| ファイル | 内容 |
|---|---|
| `sessions.json` | Project、会話の一覧、アーカイブの印、付けた名前、移した先の Project、予約、取り消した予約、開始待ちの依頼、エージェントが始めたセッションの番号、残り枠、公開中のポート |
| `settings.json` | 各 CLI の起動引数、Claude のステータス行を使うか、Codex の起動時の質問を許可したか（`consent`） |
| `codex.json` | Codex の最後の更新（時刻、前後の版、失敗の理由） |
| `mcp.json` | 使うときだけ起動する MCP サーバー（`mcpServers` の形で書く） |
| `prices.txt`（任意） | 単価の追加と上書き。書き方は `assets/prices.txt` |
| `notes/`、`pictures/` | メモ、AI に渡した画像 |
| `conversations/` | 3 社の会話ファイルへのハードリンク（Codex と Antigravity のアプリ版を含む）。起動時と 1 時間ごとに足し、消すことはない |
| `log.txt`、`update.txt` | 不具合の記録、反映の記録 |

会話は CLI の記録を読むだけで、削除しない。書き込むのは、開くために要る次の 2 つだけ。Antigravity アプリの会話は、CLI 側へ写してから開く（アプリ側の元は変えない）。Codex でアーカイブした会話は、開くときに `codex unarchive` で戻す。

## 制約

- Codex の更新で不具合が出たら、`npm install -g @openai/codex@<前の版>` で戻す（npm で入れた場合）。前の版は「起動オプション」に出る。戻したあとは自動で更新しない。Claude（native 版）は、公式のインストーラーに版の番号を渡して戻し、`DISABLE_AUTOUPDATER` で自動更新を止める。Antigravity は、版を指定して戻す方法が公式文書に見つからない。
- Utatane から起動した Claude では、利用者自身のステータス行の代わりに残り枠を出す（設定で戻せる。戻すと残り枠は取れない）。
- Antigravity に送った文は、起動オプションのうち `--model`、`--effort`、`--mode`、`--agent`、`--add-dir`、`--sandbox` だけを引き継ぐ。`--mode` がなければ、確認の多い既定のモードで動く（対話画面の既定は Auto）。確認を飛ばすオプションは渡さない。
- Antigravity から MCP の道具を使うと、Antigravity 自身の確認が出る。事前の許可は全体の許可しかなく、使わない。

画面オフ時の電源要求は、設定をオン・オフして `powercfg /requests` で SYSTEM の出入りと DISPLAY に出ないことを確かめる。AC と電池を切り替え、S0 の実機では画面オフのまま 30 分以上の作業とスマホからの開始を、設定のオン・オフそれぞれで試す。
