# Utatane: エージェント向けの指示

利用者向けの説明は `README.md`、設計の理由は `docs/DESIGN.md`、残りの作業は `docs/PLAN.md`。

`AGENTS.local.md`（Git の対象外）があれば、始める前に読む。Worktree にはないので、本体のフォルダのものを読む。

## 守ること

- **会話を消さない。** 会話は利用者の活動の記録。各 CLI の会話ファイルも `conversations/` の控えも、消す処理を作らない。
- **軽さを崩さない。** 機能を足したら `python bench/budget.py` を通し、結果を `docs/BUDGET.md` に足す。上限を超えたら、上限ではなく機能を見直す。
- **勝手に答えない。** 承認やフォルダの信頼の質問に、自動で答えない。テストでも「許可」は押さない。
- **外に公開しない。** 待受は 127.0.0.1 だけ、スマホからは Tailscale Serve だけ。Funnel は使わない。リポジトリは公開する前提で扱い、個人の情報、実際の会話、この PC に固有のパスを入れない。
- 認証情報を読まない、記録しない。
- MCP サーバーは、使うときだけ起動する。

## 確かめ方

- `cargo test --release` と `cargo build --release`（警告なし）
- 画面を変えたら `node bench/ui.cjs <画像の出力先>`（`NODE_PATH` に playwright-core）
- セッションや状態を変えたら `python bench/agents.py <信頼済みフォルダ>`（3 社に短い質問を送る）
- テスト用の起動には必ず `--data <一時フォルダ>` を付ける。付けないと、使用中のデータに触れる。

## 反映

`install.ps1` が、ビルドして `%LOCALAPPDATA%\utatane\bin` に入れ、再起動する。会話は残るが、作業中のエージェントとシェルは止まる。

- Utatane の中からは `install.ps1 -Later` を使う。ビルドのあと、外のウィンドウが全員の手が空くまで待って入れ替える。起動しなければ元の版に戻る。
- **利用者が反映してよいと言ったときだけ実行する。** 実行したら、そのターンを終える（自分が作業中だと始まらない）。
- 結果は `%LOCALAPPDATA%\utatane\update.txt`。`done` の行があれば成功。`resume_later` で確認の予約を入れておくと、再起動後に自分で確かめられる。
- 利用者が自分で行うときは、`install.cmd` をダブルクリックする。

`%LOCALAPPDATA%` を書き換えるスクリプトは PowerShell で書く。この PC の Python は Microsoft Store 版で、そこへの書き込みが別のフォルダへ振り替えられ、アプリから見えなくなる。
