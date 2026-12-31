# byte-sentry

Сигнатурный сканер для Unix.

```sh
cargo run --release -- scan signatures/demo.db <path>
```

Формат базы: `byte-sentry-v1`, затем строки `ID HEX`.
`??` означает любой байт, `A?` и `?F` — любую младшую или старшую тетраду.
