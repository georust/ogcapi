# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Async client transactions (CRUD) support for JSON resources.
- `wasm32-unknown-unknown` support for `ogcapi-client`.
- `Client::new_with` and `BlockingClient::new_with` to bring a custom `reqwest` client.
- `Client::items_with_query` and `BlockingClient::items_with_query` for server-side filtering by bbox, datetime, etc.
- Dynamic OpenAPI definition extraction.
- Types for `OGCAPI - Moving Features`
- Async OGC API - Processes execution (jobs).
- Multipart/related response support for raw OGC API - Processes results with multiple outputs.
- Echo process for testing.
- Dedicated `cite-service` for OGC Cite testsuite in CI.
- data-loader: with the feature `stac`, `--assets <url>` uploads the input to an object store.
- The OGC test suites run in CI against each backend.
- Make public base url configurable via `PUBLIC_URL` environment variable.
- Allow modifying the spawn function (`with_spawn_fn`) in `AppState`, which is used for OGC API - Processes execution, so that it can be adapted, e.g., for applying scopes.
- Allow modifying the router and OpenAPI definition in the `Service` (`get_router_mut`), e.g., for adding additional paths or for changing the info fields in the OpenAPI definition.
- Allow modifying the middleware stack in the `Service` (`get_middleware_mut`), e.g., for adding additional middleware or replacing the default ones.
- Optional JSON-FG (OGC Features and Geometries JSON) support in `ogcapi-types` behind a `json-fg` feature: JSON-FG members on `Feature` and `FeatureCollection` (`place`, `coordRefSys`, `conformsTo`, ...), `into_json_fg` conversions, the `application/vnd.ogc.fg+json` media type, and a re-export of the [`jsonfg`](https://crates.io/crates/jsonfg) crate. By [@georgeboot](https://github.com/georgeboot).
- Added `TILESETS_MAP` link relation to `ogcapi-types` for OGC API - Tiles.
- In OGC API - Processes, a synchronous execution can create a job, with `AppState::sync_process_calls_are_jobs(true)`.
- `utoipa` derives (`ToSchema`, `IntoParams`) in `ogcapi-types` are now behind the default-enabled `utoipa` feature, so the types can be used without pulling in `utoipa`. `ogcapi-types::features::geometry` is only available with this feature.
- `Bbox::union` and `Bbox::of_geometry`.
- `Bbox::intersects` (across the antimeridian) and `Datetime::intersects`.
- `ObjectDriver` behind the `object` feature: collections, features in CRS84 and jobs in an object store laid out as a static STAC catalog, in memory, local files or S3 (`s3` feature) at `OBJECT_STORE_URL`.

### Fixed

- EDR queries written and read as the standard defines them (`z`, a radius, a cube, `coords`, `Content-Crs`).
- OGC API - Processes: inputs, `Prefer`, multipart results, the paging of jobs, and dismissed and failed jobs as the standard defines them; the echo process pauses at most 60 seconds.
- PostgreSQL pages items in the order of their ids.
- A driver's `Exception` keeps its status, and various other status corrections.
- `limit=0` answers 400, and the next page's offset saturates.
- `bbox-crs` must be a CRS the collection offers.
- A second `Service` with the tiles API no longer panics.
- EDR query fixes.
- A STAC search over no collections answers an empty collection, and `bbox` and `intersects` select the items they intersect, whatever their storage CRS.
- The initial migration is as released in 0.3.0 again, so a 0.3 database migrates.
- PostgreSQL: a written geometry is transformed from CRS84 into the collection's storage CRS.
- Floats round-trip exactly.
- Fix `update_item` feature address in `ogcapi-client`.
- data-loader: extent from the features' boxes, rounded outward, none without geometries.
- `Extent.spatial` and `Extent.temporal` are `Option` again, matching the OGC spec and the published 0.3.0 crate. Regression from #26.
- Respect process execution `response` parameter.
- Service URL for OGC API - Features.
- Minor issues with OGC API - Features conformance.
- Changed enum order when deserializing `processes` inputs, so that the integers would not be deserialized as floats.
- The description fields were missing in the process summary of the OGC API Processes implementation, so they were added.
- Fixed serialization of `TileMatrixSetId` in OGC API - Tiles.
- `TileMatrixSet.uri` is omitted when unset instead of serialized as `null`, which the TMS schema rejects. Regression from #26.
- `VariableMatrixWidth` fields are renamed to `coalesce` and `max_tile_row`, matching the TMS spec, so registry definitions such as `GNOSISGlobalGrid` parse.
- The echo process follows the definition in OGC 18-062r2: `doubleInput` and `doubleOutput` are bounded (greater than 0, at most 10) with a default of 5, and a requested output is no longer silently omitted: `stringOutput` without `stringInput` answers 400.
- The inputs and outputs of a process description keep the order in which the process defines them.
- `Collection.keywords` is now gated behind the standards that define it (new `records` feature flag, `stac`, `edr`), so builds without those standards no longer fail to deserialize collections whose `keywords` use a nonconforming extension shape. By [@georgeboot](https://github.com/georgeboot).

### Changed

- BREAKING: Remove `PartialOrd` from `IntervalDatetime`.
- BREAKING: `FilterLang`'s values are `cql2-text` and `cql2-json`.
- BREAKING: a Cargo feature of a standard adds its members, and the data decides what is STAC.
- BREAKING: `JobHandler::finish` keeps a `JobOutcome`, and multipart results are written without `mail-builder`.
- BREAKING: `Feature.geometry` is an `Option`.
- BREAKING: `Service::try_new_from_env` and `Service::try_new` replace `new` and `new_with` and return a `Result`; `AppState::new` takes the `Drivers`, which `Drivers::try_new_from_env` and `Drivers::try_new_db` set up.
- BREAKING: `Collection` and `StatusInfo` have no `Default`; use `Collection::new(id)` and `StatusInfo::new(job_id)` instead.
- BREAKING: the `s3` feature is the `object` driver's S3 store, on `object_store` instead of the AWS SDK.
- BREAKING: `Error::Exception(StatusCode, String)` is `Error::ApiException(Box<Exception>)`.
- `ogcapi-client`'s `processes` feature no longer builds `ogcapi-processes`.
- BREAKING: `ogcapi-services` has a `postgres` feature, on by default.
- BREAKING: `ogcapi-processes`' default features are `greeter` only.
- An exception's `type` links its status' section of RFC 9110, or of RFC 6585 for 428, 429, 431 and 511.
- Drop `osm` example.
- Bump dependencies.
- BREAKING: `utoipa` 6, `utoipa-axum` 0.3 and `utoipa-swagger-ui` 10; the `ToSchema` impls in `ogcapi-types` now target `utoipa` 6.
- BREAKING: `Process.inputs` and `Process.outputs` are `IndexMap`s (re-exported as `ogcapi_types::processes::IndexMap`) instead of `HashMap`s.
- RustFS replaces MinIO for local S3 in `docker-compose.yml`, as the MinIO images are no longer on Docker Hub.
- Typed `z` edr query parameter.
- BREAKING: `ogcapi-client`: `Client` is now async by default. The previous blocking `Client` is available as `BlockingClient` behind the `blocking` feature flag.
- BREAKING: Make features opt-out rather than opt-in for released standards.
- BREAKING: Allow integers for feature id.
- Build documentation for all features.
- Output type for OGC API - Processes trait (execute).
- BREAKING: Changed fields to status database model for OGC API - Processes.
- Consolidate API definition for OGC cite validation.
- Set default item type of collection as `feature`.
- BREAKING: Define numeric feature id as `u64`.
- BREAKING: Remove default Crs implementation.
- BREAKING: (`OGCAPI - Processes`): Made `process` functions in `Processor` trait async, so that implementations can perform asynchronous operations.
- BREAKING: (`OGCAPI - Processes`): Split `Processor` trait into two traits: `Processor` and `DynProcessor`. The `Processor` trait is now generic over the input and output types, while the `DynProcessor` trait is object-safe and can be used for dynamic dispatch. This change allows for more flexibility in implementing processes with different input and output types.

## [0.3.0] - 2025-04-05

### Added

- This changelog.
- Badges for `docs.rs` and `crates.io`.
- Categories and keywords.

### Fixed

- Temporal extent serialization by [@jacovdbergh](https://github.com/jacovdbergh).

### Changed

- Update to 2024 edition.
- Update dependencies.
- Use top level `README.md` for `ogcapi` crate.
- Rework features to represent modules and standards in an orthogonal fashion.
- Convert CLI to example crates.
- Align `OGCAPI - Processes` with released core standard.
- Refactor `processes`.

## [0.2.0] - 2024-05-19

### Added
* Propagated `stac` feature to `ogcapi-client` by [@metasim](https://github.com/metasim) in [#11](https://github.com/georust/ogcapi/pull/11).
* Updated client `README.md` to work with latest APIs by [@metasim](https://github.com/metasim) in [#12](https://github.com/georust/ogcapi/pull/12).
* Updated workspace manifests to use relative paths to sibling packages by [@metasim](https://github.com/metasim) in [#14](https://github.com/georust/ogcapi/pull/14)
* Swap println with log::debug. by [@metasim](https://github.com/metasim) in [#17](https://github.com/georust/ogcapi/pull/17).
* Changes for usage in tile-grid by [@pka](https://github.com/pka) in [#18](https://github.com/georust/ogcapi/pull/18).


### Changed
- Various additions and fixes for types
- Reworked database schema
- Updated dependencies

## [0.1.0] - 2022-08-05

### Added

- Types for various OGC API standards and the SpatioTemporal Asset Catalog (STAC) specification
- SpatioTemporal Asset Catalog (STAC) features
- Server & Client implementation
- Add async traits for drivers (data sources)
- GDAL and Geojson importer
- Proof of concept for STAC / OGC API - Features service
- License as MIT/Apache-2.0
- Basic CI


[unreleased]: https://github.com/georust/ogcapi/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/georust/ogcapi/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/georust/ogcapi/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/georust/ogcapi/releases/tag/v0.1.0
