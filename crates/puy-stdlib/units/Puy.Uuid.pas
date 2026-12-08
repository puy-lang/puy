unit Puy.Uuid;

// UUIDs in the form of RFC 9562 (docs/spec/stdlib/Puy.Uuid/README.md): the values are System's
// TGUID, and TUuid holds the static functions that make (version 4 and 7), read and write them.
// The random numbers come from the isolate's source through System.Native, as TGUID.NewGuid.

interface

uses
  System.SysUtils;

{$I Puy.Uuid/TUuid.Interface.inc}

implementation

uses
  System.Native;

{$I Puy.Uuid/TUuid.Implementation.inc}

end.
