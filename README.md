# Strand-Braid

Track freely moving animals in real time, without attaching markers.
[Strand Camera](https://strawlab.org/strand-cam/) records video and tracks
objects in 2D with one camera. [Braid](https://strawlab.org/braid/) combines
synchronized views from multiple cameras to reconstruct 3D trajectories.
Save positions for analysis or use them immediately in a closed-loop
experiment such as [virtual reality for freely moving animals](https://strawlab.org/freemovr/).

**[User’s Guide](https://strawlab.github.io/strand-braid/)** ·
**[Downloads](https://github.com/strawlab/strand-braid/releases)** ·
**[Installation](https://strawlab.github.io/strand-braid/installation.html)** ·
**[Published protocol](https://doi.org/10.21769/BioProtoc.5901)**

## Try Braid without cameras

[![Two camera views of a honey bee approaching a flower beside its reconstructed 3D flight path. Play the 12-second video.](https://strawlab-cdn.com/assets/braid-examples/bee-flying-to-flower/v1/poster.jpg)](https://strawlab-cdn.com/assets/braid-examples/bee-flying-to-flower/v1/bee-flying-to-flower.mp4)

[Watch the flight](https://strawlab-cdn.com/assets/braid-examples/bee-flying-to-flower/v1/bee-flying-to-flower.mp4)
at half speed. The rings show where the bee’s estimated 3D position falls
in each camera image. The lines show which cameras contributed to the estimate.
Recordings and data by [Harrap and Straw (2026)](https://doi.org/10.5281/zenodo.18480289)
under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). Braid adds the overlays.

1. Download and extract the [flower flight example (20.6 MB ZIP)](https://strawlab-cdn.com/assets/braid-examples/bee-flying-to-flower/v1/20250630_174010_bee-flying-to-flower-example-v1.zip).
2. Open the [BRAIDZ viewer](https://braidz.strawlab.org/) and select
   `20250630_174010_original.braidz`. The viewer reads the file locally.
   You should see five cameras and one 3D trajectory.
3. [Recreate the video](docs/user-docs/users-guide/src/examples/bee-flying-to-flower.md)
   with Strand-Braid 1.0.0 or later, or [explore the other flights](docs/user-docs/users-guide/src/examples/gallery.md).

## Documentation

See the [draft compatibility commitment for Strand-Braid 1.x](docs/user-docs/users-guide/src/compatibility.md)
for what to expect when upgrading scripts, configurations and recordings.

| Category | Type | Path | Description |
| :--- | :--- | :--- | :--- |
| User | User Guide | [docs/user-docs/users-guide/src/*.md](docs/user-docs/users-guide/src) | Installation, calibration, and troubleshooting |
| User | General | [docs/user-docs/README.md](docs/user-docs/README.md) | Introduction to user package |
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

Harrap MJM, Straw AD. Low-Latency Multicamera 3D Tracking of Insects With Braid.
Bio-protocol 16(24), e5901 [doi:10.21769/BioProtoc.5901](https://doi.org/10.21769/BioProtoc.5901)

See [Following the Braid protocol with 1.0.0](docs/user-docs/users-guide/src/protocol-paper-changes.md)
for changes by protocol step, including the required pylon and Rerun versions.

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
