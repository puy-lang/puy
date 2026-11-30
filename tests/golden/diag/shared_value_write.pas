program SharedValueWrite;

// `S.Value` of a `TShared<T>` is a property that is only read (docs/spec/isolates.md 5.3): a
// field of it written is E0707, and one passed to a `var` parameter is E0706, as for any
// property of a record (docs/spec/objects.md 2.6).

uses
  Puy.Isolates;

type
  TConfig = record
    Name: string;
    Ports: TArray<Integer>;
  end;
  TBox = record
  private
    FConfig: TConfig;
  public
    property Config: TConfig read FConfig;
  end;

procedure Change(var S: string);
begin
  S := 'x';
end;

var
  S: TShared<TConfig>;
  B: TBox;

begin
  S.Value.Name := 'a';
  S.Value.Ports[0] := 1;
  Change(S.Value.Name);
  B.Config.Name := 'b';
end.
