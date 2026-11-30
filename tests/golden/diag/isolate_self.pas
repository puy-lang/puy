program IsolateSelf;

// E0792 (isolates.md 2.5): an anonymous method passed to another isolate cannot use `Self`
// (once per body, at the first use). A `class var`, a static method and, in a class method, a
// class method that is not virtual need no `Self`; neither does a member named by its type. In
// an instance method, a class method that is not virtual uses `Self` (its class is the
// instance's).

uses
  Puy.Isolates;

type
  TWorker = class
  private
    FCount: Integer;
  public
    class var Runs: Integer;
    class procedure Log; static;
    class procedure Note;
    class procedure Hook; virtual;
    procedure Go;
    class procedure ClassGo;
  end;

procedure Start(const P: TIsolateProc);
begin
end;

class procedure TWorker.Log;
begin
end;

class procedure TWorker.Note;
begin
end;

class procedure TWorker.Hook;
begin
end;

procedure TWorker.Go;
begin
  Start(procedure begin WriteLn(FCount); WriteLn(Self.FCount) end);
  Start(procedure begin Runs := Runs + 1; Log; TWorker.Note end);
  Start(procedure begin Note end);
end;

class procedure TWorker.ClassGo;
begin
  Start(procedure begin Note; Log; Runs := 0 end);
  Start(procedure begin Hook end);
end;

begin
  TWorker.ClassGo;
end.
