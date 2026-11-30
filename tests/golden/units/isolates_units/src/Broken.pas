unit Broken;

// Fails to initialize in the second isolate started.

interface

uses
  System.SysUtils, Puy.Isolates;

implementation

initialization
  if TIsolate.Number = 2 then
    raise EConvertError.Create('no settings');
end.
