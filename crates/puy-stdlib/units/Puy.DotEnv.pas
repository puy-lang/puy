unit Puy.DotEnv;

// Read .env files as an ordered table of strings and convert them through Puy.Serialization.
// See docs/spec/stdlib/Puy.DotEnv/README.md.

interface

uses
  Puy.Serialization,
  System.Generics.Collections,
  System.SysUtils;

{$I Puy.DotEnv/TDotEnv.Interface.inc}
{$I Puy.DotEnv/TDotEnvSerialReader.Interface.inc}

implementation

uses
  Puy.OS,
  System.IOUtils,
  System.Math,
  System.NetEncoding,
  System.Rtti;

{$I Puy.DotEnv/TDotEnv.Implementation.inc}
{$I Puy.DotEnv/TDotEnvSerialReader.Implementation.inc}

end.
