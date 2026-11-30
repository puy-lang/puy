unit Broken;

// Fails to initialize in the isolates of the pool (named `parallel`).

interface

uses
  System.SysUtils, Puy.Isolates;

var
  Ready: Boolean;

implementation

initialization
  if TIsolate.Name = 'parallel' then
    raise EConvertError.Create('no settings');
  Ready := True;
end.
