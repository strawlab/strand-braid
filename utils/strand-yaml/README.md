# strand-yaml

Read and write YAML as Strand Camera and Braid do.

This is a thin layer over [`serde-saphyr`](https://crates.io/crates/serde-saphyr)
which fixes its options in one place. Every crate of the workspace reads and
writes YAML through it, so that all of them agree on the details, and so that
those details stay what they were when the workspace used `serde_yaml` 0.9, up
to version 1.0.0-rc.6. Files written then have to stay readable, and released
versions and other software (Python scripts, for instance) read the files
written now.

```rust
#[derive(serde::Serialize, serde::Deserialize)]
struct Config {
    name: String,
    threshold: u8,
}

let text = strand_yaml::to_string(&Config { name: "left".into(), threshold: 30 }).unwrap();
assert_eq!(text, "name: left\nthreshold: 30\n");
let config: Config = strand_yaml::from_str(&text).unwrap();
assert_eq!(config.threshold, 30);
```

## Writing

A string is written without quotes unless it would be read back as something
else. `serde-saphyr` by default also quotes what YAML 1.1 takes for another
type, and that default is turned off here. The case which matters is a time:

```yaml
original_recording_time: 2026-06-25T17:16:03.339709124+02:00
```

This is how `braid_metadata.yml` in a `.braidz` file has had it since 2022. A
YAML 1.1 reader such as PyYAML reads it as a date and time, and would read the
quoted form as text, so quoting it would change what existing analysis scripts
get. A string of any length is written on one line; one with line breaks is
written as a literal block (`|`).

Two things differ from what `serde_yaml` 0.9 wrote:

- A string which needs quotes gets double quotes (`"1234"`), not single quotes
  (`'1234'`).
- A float in exponent notation has a decimal point and a signed exponent
  (`1.0e-7`), which a YAML 1.1 reader takes for a number. `serde_yaml` wrote
  `1e-7`, which such a reader takes for text.

and one thing differs in what the types of the workspace look like in YAML:

- An enum variant with data is written as a map with the variant as its only
  key (`Circle: {...}`). `serde_yaml` 0.9 wrote a tag (`!Circle`) unless the
  field was marked with `serde_yaml::with::singleton_map`. Both forms are read.
  A released version reads only the form it wrote, so it does not read a
  variant with data in a field which it wrote as a tag. See the changelog of
  the workspace for the fields concerned.

## Reading

Where a string is expected, an empty value, `~` and `null` are read as the
text they are written with (`""`, `"~"` and `"null"`), as `serde_yaml` read
them. `serde-saphyr` refuses them by default.

Everything else is as `serde-saphyr` has it by default, which includes limits
on the size of a document (250,000 nodes) that `serde_yaml` did not have.
