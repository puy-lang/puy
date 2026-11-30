program TasksDestroyed;

// What a task holds is let go of when it ends: the function it was given and what that
// captured, its future once nobody else refers to it, and a value its frames hold while it is
// dropped after <main> (docs/spec/tasks.md 4, 8.1). A destructor that waits runs in its own
// task: the rest of the release work stays with that task (2.2).

uses
  Puy.Tasks;

type
  TNoisy = class(TRefObject)
    Name: string;
    constructor Create(const AName: string);
    destructor Destroy; override;
  end;

  TWaitingDtor = class(TRefObject)
    destructor Destroy; override;
  end;

constructor TNoisy.Create(const AName: string);
begin
  inherited Create;
  Name := AName;
end;

destructor TNoisy.Destroy;
begin
  WriteLn('destroy ', Name);
  inherited Destroy;
end;

destructor TWaitingDtor.Destroy;
begin
  WriteLn('dtor before yield');
  TTask.Yield;
  WriteLn('dtor after yield');
  inherited Destroy;
end;

var
  Never: ITask;

// The task's function captures a variable of its own routine
function Start: IFuture<string>;
begin
  var Captured := TNoisy.Create('captured');
  Result := TTask.Future<string>(
    function: string
    begin
      Result := Captured.Name;
    end);
end;

begin
  var F := Start;
  WriteLn('value ', F.Value);
  F := nil;
  WriteLn('future gone');

  var G := TTask.Future(
    procedure
    begin
      var W := TWaitingDtor.Create;
      W := nil;
      WriteLn('task after dtor');
    end);
  WriteLn('main runs while the destructor waits');
  TTask.Yield;
  G.Wait;

  Never := TTask.Future(
    procedure
    begin
      var Held := TNoisy.Create('held');
      TTask.Yield;
      Never.Wait;
      WriteLn(Held.Name);
    end);
  WriteLn('main ends');
end.
