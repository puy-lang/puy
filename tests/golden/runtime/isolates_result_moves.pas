program IsolatesResultMoves;

// The contents of an isolate's result move out of it when nothing else refers to them
// (docs/spec/isolates.md 3.2), which no program can tell from a copy: an array two fields share
// is still shared, and what a global variable or a frozen value holds too stays whole there.

uses
  System.SysUtils, Puy.Isolates;

type
  TPair = record
    First, Second: TArray<Integer>;
    Name: string;
  end;

var
  Kept: TArray<Integer>;

begin
  var Pair := TIsolate.Run<TPair>(
    function: TPair
    begin
      Result := Default(TPair);
      Result.First := [1, 2, 3];
      Result.Second := Result.First;
      Result.Name := 'pair ' + IntToStr(Length(Result.First));
    end).Value;
  Pair.First[0] := 10;
  WriteLn(Pair.Second[0], ' ', Pair.Second[2], ' ', Pair.Name);

  var FromGlobal := TIsolate.Run<TArray<Integer>>(
    function: TArray<Integer>
    begin
      Kept := [4, 5];
      Result := Kept;
    end).Value;
  WriteLn(FromGlobal[0], ' ', FromGlobal[1], ' ', Length(Kept));

  var Shared := TShared<string>.Create('frozen ' + IntToStr(7));
  var Text := TIsolate.Run<string>(function: string begin Result := Shared.Value; end).Value;
  WriteLn(Text, ', ', Shared.Value);
end.
