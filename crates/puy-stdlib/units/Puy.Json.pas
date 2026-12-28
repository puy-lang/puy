unit Puy.Json;

// The typed conversion of JSON (docs/spec/stdlib/Puy.Json/README.md): the writer and the reader
// of Puy.Serialization for JSON, over TJsonTextWriter and TJsonTextReader (no DOM in between).
//
// Split as System.Math: Name.Interface.inc holds the declarations and Name.Implementation.inc
// the bodies of one group, read only when a program names one of them.
// TJsonDom's group is also read with the group of Puy.Serialization that declares
// SerialRttiUseJson<T> and SerialRttiReadJson<T>, whose instantiations' bodies call
// TJsonDom.UseInRtti and ReadInRtti (docs/spec/collections.md 1.2).

interface

uses
  Puy.Serialization,
  System.Classes,
  System.JSON,
  System.JSON.Readers,
  System.JSON.Types,
  System.JSON.Writers,
  System.Rtti,
  System.SysUtils;

{$I Puy.Json/TJsonSerialWriter.Interface.inc}
{$I Puy.Json/TJsonSerialReader.Interface.inc}
{$I Puy.Json/TJsonDom.Interface.inc}
{$I Puy.Json/TJson.Interface.inc}

implementation

uses
  System.Math,
  System.NetEncoding;

{$I Puy.Json/TJsonSerialWriter.Implementation.inc}
{$I Puy.Json/TJsonSerialReader.Implementation.inc}
{$I Puy.Json/TJsonDom.Implementation.inc}
{$I Puy.Json/TJson.Implementation.inc}

end.
