unit Finisher;

interface

implementation

uses
  System.SysUtils, TestExt;

finalization
  try
    SpawnApply(
      function(X: Integer): Integer
      begin
        WriteLn('not reached');
        Result := X;
      end, 1);
  except
    on E: EInvalidOperation do
      WriteLn('finalization: ', E.ClassName, ': ', E.Message);
  end;
end.
