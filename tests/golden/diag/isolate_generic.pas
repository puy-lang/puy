program IsolateGeneric;

// The checks of isolates.md 1.3 inside generic definitions are made by instantiation: the type
// argument written by the user is the primary, and the places in the definitions that pass the
// value are secondary (`passed to another isolate here`), outermost first.

uses
  Puy.Isolates;

type
  TNode = class
  end;
  TCell<T> = class
    Value: TShared<T>;
  end;
  TStore<T> = class
    Cell: TCell<T>;
    procedure Send(const Item: T);
  end;

procedure Start(const P: TIsolateProc);
begin
end;

procedure TStore<T>.Send(const Item: T);
begin
  Start(procedure var L: TArray<T>; begin L := [Item]; WriteLn(Length(L)) end);
end;

// The types in the heading of a generic routine are checked by its instantiation
function Get<T>: TIsolateFunc<T>;
begin
  Result := nil;
end;

procedure Take<T>(const F: TIsolateFunc<T>);
begin
end;

procedure Run<T>(const V: T);
begin
  Start(procedure var L: TArray<T>; begin L := [V]; WriteLn(Length(L)) end);
end;

var
  Ok: TStore<Integer>;
  Bad: TStore<TNode>;

begin
  Ok := TStore<Integer>.Create;
  Ok.Send(1);
  Bad := TStore<TNode>.Create;
  Bad.Send(nil);
  Run<string>('a');
  Run<TNode>(nil);
  Get<TNode>;
  Take<IInterface>(nil);
end.
