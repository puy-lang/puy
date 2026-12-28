program RefcountFreeRemoved;

uses System.SysUtils, System.Classes;

// `puy fix` removes a `Free` that has nothing to execute after it in its routine, with the
// `try..finally` when the `finally` block holds nothing else (objects.md 3.2).

procedure Print(S: TStream);
begin
  WriteLn(S.Size);
end;

// The whole `try..finally` goes and its body moves out; comments and strings stay.
procedure Whole;
var
  F: TMemoryStream;
begin
  F := TMemoryStream.Create;
  try // write it
    // one byte
    F.Size := 1;

    if F.Size > 0 then
      Print(F);
    WriteLn('''
        two
      lines
      ''');
    { a comment of
      two lines }
    WriteLn('done');
    // the end
  finally
    F.Free;
  end;
end;

// The frees after it go too, so nothing is left to execute after the first one.
procedure Several;
var
  F, G: TMemoryStream;
begin
  F := TMemoryStream.Create;
  G := TMemoryStream.Create;
  try
    Print(F);
    Print(G)
  finally
    G.Free;
    F.Free;
  end;
end;

procedure Nested;
begin
  var F := TStringStream.Create('text');
  try
    var R := TStreamReader.Create(F);
    try
      WriteLn(R.ReadLine);
    finally
      R.Free;
    end;
  finally
    F.Free;
  end;
end;

// Without `try..finally`, and in the last statements of a branch.
procedure Plain(S: TMemoryStream; Twice: Boolean);
begin
  Print(S);
  if Twice then
  begin
    Print(S);
    S.Free;
  end
  else
    case S.Size of
      0:
        begin
          WriteLn('empty');
          S.Destroy
        end;
    end;
end;

// The other statements of the `finally` block stay.
procedure Others;
var
  F: TMemoryStream;
begin
  F := TMemoryStream.Create;
  try
    Print(F);
  finally
    WriteLn('finally');
    F.Free;
  end;
end;

procedure Anonymous;
begin
  var P: TProc := procedure
    begin
      var F := TMemoryStream.Create;
      try Print(F); finally F.Free; end;
    end;
  P();
end;

// A routine may be left without a statement.
procedure Only(S: TMemoryStream);
begin
  S.Free;
end;

begin
  Whole;
  Several;
  Nested;
  Plain(TMemoryStream.Create, True);
  Plain(TMemoryStream.Create, False);
  Others;
  Anonymous;
  Only(TMemoryStream.Create);
end.
