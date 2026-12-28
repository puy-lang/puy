// puy-test: variable-dump, skip-web
// The inline variables shown are those that can be seen where each frame stopped: every routine
// calls the next one from another place around the scopes of its own.
program vars_inline;

{$WARN unused-variable OFF}
{$WARN unused-value OFF}

uses
  System.SysUtils, System.Generics.Collections;

function Fail(N: Integer): Integer;
begin
  if N = 2 then
    raise EInvalidOperation.Create('stop');
  Result := N;
end;

// The value of the last iteration is not that of the variable declared anew
procedure NextIteration;
begin
  for var N := 1 to 3 do
  begin
    var Before := N * 10;
    var Value := Fail(N);
    var After := Value;
  end;
end;

// Stopped in the expressions of the declaration, also when an anonymous method captures the
// variable: not the value of the last iteration
procedure InDeclaration;

  function Numbers(N: Integer): TArray<Integer>;
  begin
    if N = 2 then
      NextIteration;
    Result := [N];
  end;

  function Low(N: Integer): Integer;
  begin
    if N = 2 then
      for var Pass := 1 to 2 do
        for var Item in Numbers(Pass) do
        begin
          var Use: TFunc<Integer> :=
            function: Integer
            begin
              Result := Item;
            end;
        end;
    Result := N;
  end;

  function High(N: Integer): Integer;
  begin
    if N = 2 then
      for var Pass := 1 to 2 do
        for var Plain := Low(Pass) to 1 do
          WriteLn('low');
    Result := N;
  end;

  function Value(N: Integer): Integer;
  begin
    if N = 2 then
      for var Pass := 1 to 2 do
        for var Plain := 1 to High(Pass) do
          WriteLn('high');
    Result := N;
  end;

  function Kept(N: Integer): Integer;
  begin
    if N = 2 then
      for var Pass := 1 to 2 do
      begin
        var Taken := Value(Pass);
        var Use: TProc :=
          procedure
          begin
            Taken := 0;
          end;
      end;
    Result := N;
  end;

begin
  for var Pass := 1 to 2 do
  begin
    var Late: Integer;
    Kept(Pass);
    Late := Pass;
    var Use: TProc :=
      procedure
      begin
        Late := 0;
      end;
  end;
end;

// Of the variables of the same name, the one of the block that runs
procedure SameName;
begin
  for var I := 1 to 5 do
  begin
    var Text := 'first';
    if I = 3 then
      Break;
  end;
  for var I := 7 downto 7 do
  begin
    var Text := 'second';
    InDeclaration;
  end;
  for var I := 1 to 2 do
  begin
    var Text := 'third';
  end;
end;

// Nothing is left of a block that ended, with the next statement in the same basic block
procedure AfterBlock;
begin
  begin
    var Gone := 1;
  end;
  SameName;
  var Later := 2;
end;

// The scope of a variable declared right in a branch is its declaration
procedure Branches(Kind: Integer);
begin
  if Kind = 0 then
    var A := 1
  else if Kind = 1 then
  begin
    var B := 2;
    case Kind of
      0: var C := 3;
      1:
        begin
          var D, Twin: Integer;
          AfterBlock;
          D := 4;
        end;
    else
      var F := 5;
    end;
  end
  else
    var G := 6;
end;

// The condition of `until` sees the variables of the body
procedure InCondition;

  function Done(Count: Integer): Boolean;
  begin
    if Count = 2 then
      Branches(1);
    Result := False;
  end;

begin
  var Count := 0;
  repeat
    Inc(Count);
    var Half := Count / 2;
  until Done(Count);
end;

// `Exit` goes through the `finally` block, which does not see the variables of the body
procedure InFinally;
begin
  for var Round := 1 to 2 do
    try
      var InBody := Round;
      if InBody = 1 then
        Exit;
    finally
      var InBlock := 'finally';
      InCondition;
    end;
end;

// A variable an anonymous method captured, in the frame of the method and in its own
procedure Captured;
begin
  for var K := 1 to 2 do
  begin
    var Seen := K * 100;
    var Other := 'not captured';
    var Run: TProc :=
      procedure
      begin
        var Mine := Seen + 1;
        if K = 2 then
          InFinally;
        Seen := Mine;
      end;
    Run();
  end;
  for var K := 1 to 2 do
  begin
    var Seen := K;
    var Run: TProc :=
      procedure
      begin
        WriteLn(Seen);
      end;
  end;
end;

// `E` is seen in its own clause only, and so is what the clause declares
procedure InHandler;
begin
  try
    var Text := 'x';
    WriteLn(StrToInt(Text));
  except
    on E: ERangeError do
      var Missed := 1;
    on E: EConvertError do
    begin
      var Handled := True;
      Captured;
    end;
    on E: Exception do
      var Missed := 2;
  end;
end;

procedure AfterHandler;
begin
  try
    WriteLn(StrToInt('y'));
  except
    on E: EConvertError do
      var Handled := True;
  end;
  InHandler;
end;

// The loop variables of the three forms of `for..in`
procedure Loops;
begin
  var List := TList<string>.Create;
  var Numbers: TArray<Integer> := [5, 6];
  try
    List.Add('one');
    for var S in List do
      for var C in 'ab' do
        for var B in Numbers do
          AfterHandler;
    for var S in List do
      WriteLn(S);
  finally
    List.Free;
  end;
end;

begin
  for var First := 1 to 1 do
    WriteLn(First);
  var Main := 'main';
  Loops;
  var Never := 0;
end.
