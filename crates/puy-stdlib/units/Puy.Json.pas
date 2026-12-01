unit Puy.Json;

// The typed conversion of JSON (docs/spec/stdlib/Puy.Json/README.md): the writer and the reader
// of Puy.Serialization for JSON, over TJsonTextWriter and TJsonTextReader (no DOM in between).
//
// Split as System.Math: Name.Interface.inc holds the declarations and Name.Implementation.inc
// the bodies of one group, read only when a program names one of them.

interface

uses
  System.SysUtils, System.JSON.Types, System.JSON.Readers, System.JSON.Writers,
  Puy.Serialization;

{$I Puy.Json/TJsonSerialWriter.Interface.inc}
{$I Puy.Json/TJsonSerialReader.Interface.inc}

implementation

uses
  System.Math, System.NetEncoding;

{$I Puy.Json/TJsonSerialWriter.Implementation.inc}
{$I Puy.Json/TJsonSerialReader.Implementation.inc}

end.
