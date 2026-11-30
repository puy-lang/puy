program IsolateConversion;

// E0793 (isolates.md 2.2): only an anonymous method written in place, a global routine and a
// class method named by its type can be converted to `TIsolateProc` / `TIsolateFunc<T>`. A value
// of the same type can be assigned, and a value of another shape stays E0702.

uses
  System.SysUtils, Puy.Isolates;

type
  TJob = class
    class procedure Run;
    class procedure RunStatic; static;
    procedure Step;
  end;
  TJobClass = class of TJob;

class procedure TJob.Run;
begin
end;

class procedure TJob.RunStatic;
begin
end;

procedure TJob.Step;
begin
end;

procedure Global;
begin
end;

function Answer: Integer;
begin
  Result := 42;
end;

procedure Start(const P: TIsolateProc);
begin
end;

procedure Main;
var
  P, Q: TIsolateProc;
  F: TIsolateFunc<Integer>;
  T: TProc;
  Job: TJob;
  C: TJobClass;

  procedure Nested;
  begin
  end;

begin
  Job := nil;
  C := TJob;
  T := procedure begin end;
  P := procedure begin end;
  P := Global;
  P := TJob.Run;
  P := TJob.RunStatic;
  F := Answer;
  Q := P;
  T := P;
  P := T;
  Start(T);
  P := Job.Step;
  P := C.Run;
  P := Nested;
  F := Global;
end;

begin
  Main;
end.
