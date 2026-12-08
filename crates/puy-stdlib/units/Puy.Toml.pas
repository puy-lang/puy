unit Puy.Toml;

// TOML 1.0 (docs/spec/stdlib/Puy.Toml/README.md): the DOM and its writing in Pascal, the parsing
// in Rust (the crate puy-toml, through Puy.Toml.Native), and the typed conversion through
// Puy.Serialization.

interface

uses
  System.SysUtils, System.Generics.Collections, Puy.Serialization;

{$I Puy.Toml/TTomlValue.Interface.inc}
{$I Puy.Toml/TTomlSerialWriter.Interface.inc}
{$I Puy.Toml/TTomlSerialReader.Interface.inc}
{$I Puy.Toml/TToml.Interface.inc}

implementation

uses
  System.Math, System.IOUtils, System.NetEncoding, Puy.Toml.Native;

{$I Puy.Toml/TTomlValue.Implementation.inc}
{$I Puy.Toml/TTomlSerialWriter.Implementation.inc}
{$I Puy.Toml/TTomlSerialReader.Implementation.inc}
{$I Puy.Toml/TToml.Implementation.inc}

end.
