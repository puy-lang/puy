unit Config;

// The units of every isolate run their initialization and finalization (docs/spec/isolates.md
// 12.2). An isolate cannot be started during either (12.4).

interface

uses
  System.SysUtils, Puy.Isolates;

var
  // Set by the entry of an isolate: what its initialization and finalization do
  FailFinalization: Boolean;

implementation

initialization
  if TIsolate.IsMain then
  try
    TIsolate.Run(procedure begin end);
  except
    on E: Exception do
      WriteLn('initialization: ', E.ClassName, ': ', E.Message);
  end;

finalization
  if FailFinalization then
    raise EConvertError.Create('finalization failed');
  if TIsolate.IsMain then
  try
    TIsolate.Run(procedure begin end);
  except
    on E: Exception do
      WriteLn('finalization: ', E.ClassName, ': ', E.Message);
  end;
  Flush(Output);
end.
