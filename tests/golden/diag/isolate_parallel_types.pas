program IsolateParallelTypes;

// E0794 (isolates.md 1.3, 17.1): the type arguments of `TIsolateProc<T>` and
// `TIsolateFunc<T, R>` are transferable, for the items and the results of `TParallel`. The
// functions passed take the checks of `TIsolateProc` (E0790 for a captured variable of a class).

uses
  System.SysUtils, Puy.Isolates;

type
  TNode = class
  end;

procedure Main;
var
  Node: TNode;
  P: TIsolateProc<string>;
  F: TIsolateFunc<Integer, TArray<string>>;
  Bad: TIsolateProc<TNode>;
  Worse: TIsolateFunc<Integer, TNode>;
begin
  Node := TNode.Create;
  TParallel.&For(1, 2,
    procedure(const I: Integer)
    begin
      WriteLn(Node.ClassName);
    end);
  Node.Free;
end;

begin
  Main;
end.
