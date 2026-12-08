unit Puy.DotEnv;

// Read .env files as an ordered table of strings and convert them through Puy.Serialization.
// See docs/spec/stdlib/Puy.DotEnv/README.md.

interface

uses
  System.SysUtils, System.Generics.Collections, Puy.Serialization;

{$I Puy.DotEnv/TDotEnv.Interface.inc}
{$I Puy.DotEnv/TDotEnvSerialReader.Interface.inc}

implementation

uses
  System.IOUtils, System.Math, System.NetEncoding, System.Rtti, Puy.OS;

{$I Puy.DotEnv/TDotEnv.Implementation.inc}
{$I Puy.DotEnv/TDotEnvSerialReader.Implementation.inc}

end.
