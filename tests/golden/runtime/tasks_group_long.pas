program TasksGroupLong;

// A group that keeps starting short children for a long time (a server's connections) does
// not keep the children that have finished without failing: its memory stays flat.

uses
  System.SysUtils, Puy.Tasks, Puy.Runtime;

procedure Spawn(const Group: TTaskGroup; Count: Integer);
begin
  for var I := 1 to Count do
  begin
    Group.Future(
      procedure
      begin
      end);
    if I mod 100 = 0 then
      TTask.Yield;
  end;
  TTask.Yield;
end;

begin
  try
    TTask.Group(
    procedure(Group: TTaskGroup)
    begin
      Spawn(Group, 2000);
      var Before := TMemory.IsolateUsed;
      Spawn(Group, 20000);
      WriteLn('grew by more than 64 KiB: ', TMemory.IsolateUsed - Before > 65536);
      // A failed child is still kept for the group's result.
      Group.Future(
        procedure
        begin
          raise EConvertError.Create('child failed');
        end);
      Spawn(Group, 2000);
    end);
  except
    on E: EConvertError do
      WriteLn('group: ', E.Message);
  end;
end.
