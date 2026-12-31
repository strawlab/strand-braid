# Strand-Braid

[![User's Guide](https://img.shields.io/badge/docs-User's%20Guide-blue.svg?logo=Gitbook)](https://strawlab.github.io/strand-braid/)

## Description

[Strand Camera](https://strawlab.org/strand-cam/) is low-latency camera
acquisition and tracking software. It is useful for 2D tracking of animals,
robots, or other moving objects. It also serves as the basis for 3D tracking
using Braid.

[Braid](https://strawlab.org/braid/) is multi-camera acquisition and tracking
software. It is useful for 3D tracking of animals, robots, or other moving
objects. It operates with low latency and is suitable for closed-loop
experimental systems such as [virtual reality for freely moving
animals](https://strawlab.org/freemovr/).

This repository is a mono repository that houses the source code for both pieces
of software as well as many other related pieces, mostly written as Rust crates.

Users, as opposed to developers, of this software should refer to the
[docs/user-docs directory](docs/user-docs) which contains user
documentation and scripts for interacting with the software and performing data
analysis.

## Documentation

| Category | Type | Path | Description |
| :--- | :--- | :--- | :--- |
| User | User Guide | [docs/user-docs/users-guide/src/*.md](docs/user-docs/users-guide/src) | Installation, calibration, and troubleshooting |
| User | General | [docs/user-docs/README.md](docs/user-docs/README.md) | Introduction to user package |
| User | Main | [README.md](README.md) | Repository entry point |
| Dev | Architecture | [docs/developer-docs/repository-organization.md](docs/developer-docs/repository-organization.md) | Monorepo structure and components |
| Dev | Component | Various `README.md` | Library APIs and build instructions |
| Dev | Embedding | [docs/developer-docs/embedding-strand-camera.md](docs/developer-docs/embedding-strand-camera.md) | Running Strand Camera as a library inside another application |
| Dev | History | [CHANGELOG.md](CHANGELOG.md) | Versioning and change history |
| Dev | Schema versioning | [braid/braid-types/braidz-schema-versioning.md](braid/braid-types/braidz-schema-versioning.md) | `braidz` schema versioning policy and history |
| Dev | Legal | [COPYRIGHT](COPYRIGHT), [LICENSE-APACHE](LICENSE-APACHE), [LICENSE-MIT](LICENSE-MIT), [code_of_conduct.md](code_of_conduct.md) | Licensing and contribution guidelines |


## Discussion

* [Google Group: multi-camera software from the Straw Lab](https://groups.google.com/g/multicams)

## Citation

If you use Braid, please cite the protocol paper and report the software
version you used.

* Harrap MJM, Straw AD (2026). [Low-Latency Multicamera 3D Tracking of
  Insects With Braid](https://doi.org/10.21769/BioProtoc.5901).
  *Bio-protocol* **16**(24), e5901.

Straw et al. describe the methods behind Flydra, Braid’s predecessor.

* Straw AD, Branson K, Neumann TR, Dickinson MH (2011).
  [Multicamera Realtime 3D Tracking of Multiple Flying Animals](https://doi.org/10.1098/rsif.2010.0230).
  *Journal of the Royal Society Interface* **8**(56), 395–409.

For underwater tracking with cameras above the water, please also cite
Stowers et al. (2017).

* Stowers JR\*, Hofbauer M\*, Bastien R, Griessner J⁑, Higgins P⁑, Farooqui S⁑,
  Fischer RM, Nowikovsky K, Haubensak W, Couzin ID, Tessmar-Raible K✎, Straw
  AD✎. Virtual Reality for Freely Moving Animals. *Nature Methods 14*, 995–1002
  (2017) [doi:10.1038/nmeth.4399](https://dx.doi.org/10.1038/nmeth.4399)

## Installing

Please see the [Installation section of our User
Guide](https://strawlab.github.io/strand-braid/installation.html).

## Building for Development

Please see [docs/developer-docs/building-for-development.md](docs/developer-docs/building-for-development.md) for detailed instructions.

## License

Development of this software is led by Prof. Dr. Andrew Straw at the
University of Freiburg, Germany.

Except where noted otherwise (in individual files and crates), this
open-source software is dual licensed under either of

 * Apache License, Version 2.0, ([LICENSE-APACHE](LICENSE-APACHE) or
   http://www.apache.org/licenses/LICENSE-2.0)
 * MIT license ([LICENSE-MIT](LICENSE-MIT) or
   http://opensource.org/licenses/MIT)

at your option. See [COPYRIGHT](COPYRIGHT) for details. A small number of
crates and files are derived from third-party code and carry different
licenses (for example BSD-2-Clause or BSD-3-Clause), as noted in their
file headers and `Cargo.toml` `license` fields.

## Funding and Acknowledgments

Strand Camera and Braid are developed partly via the [BeeTracked
project](https://strawlab.org/2021/09/20/beetracked/), which is funded by the
[VolkswagenStiftung](https://www.volkswagenstiftung.de/en). Further support
comes from the [University of Freiburg](https://uni-freiburg.de).

## Contributions

Contributions of any kind are welcome as a pull request.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in this software by you, as defined in the Apache-2.0 license,
shall be dual licensed under the terms described in the [License](#license)
section above, without any additional terms or conditions.

## Code of conduct

Anyone who interacts with this software in any space, including but not limited
to this GitHub repository, must follow our [code of
conduct](code_of_conduct.md).
