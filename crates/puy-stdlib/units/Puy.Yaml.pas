unit Puy.Yaml;

// YAML 1.2 (docs/spec/stdlib/Puy.Yaml/README.md): the DOM and its writing in Pascal, the parsing
// in Rust (the crate puy-yaml, through Puy.Yaml.Native), and the typed conversion through
// Puy.Serialization.

interface

uses
  Puy.Serialization,
  System.Generics.Collections,
  System.SysUtils;

{$I Puy.Yaml/TYamlValue.Interface.inc}
{$I Puy.Yaml/TYamlSerialWriter.Interface.inc}
{$I Puy.Yaml/TYamlSerialReader.Interface.inc}
{$I Puy.Yaml/TYaml.Interface.inc}

implementation

uses
  Puy.Yaml.Native,
  System.IOUtils,
  System.Math,
  System.NetEncoding;

{$I Puy.Yaml/TYamlValue.Implementation.inc}
{$I Puy.Yaml/TYamlSerialWriter.Implementation.inc}
{$I Puy.Yaml/TYamlSerialReader.Implementation.inc}
{$I Puy.Yaml/TYaml.Implementation.inc}

end.
