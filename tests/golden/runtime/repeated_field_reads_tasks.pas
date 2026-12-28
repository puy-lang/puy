program RepeatedFieldReadsTasks;

uses
  Puy.Tasks;

// A field read again after a wait is read again (design/vm.md 3.15, rule 17): what another task
// wrote during the wait is seen, in one block and around a loop

type
  TShared = class
    Stop: Boolean;
    Count: Integer;
  end;

begin
  var S := TShared.Create;
  var T := TTask.Future(
    procedure
    begin
      for var I := 1 to 3 do
      begin
        S.Count := S.Count + S.Count + 1;
        TTask.Yield;
      end;
      S.Stop := True;
    end
  );
  var Before := S.Count;
  TTask.Yield;
  WriteLn(Before, ' ', S.Count > Before);
  Before := S.Count + S.Count;
  TTask.Yield;
  WriteLn(Before, ' ', S.Count + S.Count);
  while not S.Stop do
    TTask.Yield;
  T.Wait;
  WriteLn(S.Count);
  S.Free;
end.
