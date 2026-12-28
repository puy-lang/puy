program ReadLnAsciiMixed;

// The text of an ASCII line is read where its bytes are, and a line with other characters is
// decoded (docs/spec/semantics.md 6.2). Read, ReadLn, Eof, Eoln and TConsole.Input in turn on
// lines of both kinds go on where the one before stopped.

uses
  System.SysUtils, Puy.Console;

procedure Show(const S: string);
begin
  Write(Length(S), ':');
  for var C in S do
    if Ord(C) < 127 then
      Write(' ', C)
    else
      Write(' #', Ord(C));
  WriteLn;
end;

// N bytes of the stream
procedure Stream(N: Integer);
var
  B: TBytes;
begin
  SetLength(B, N);
  TConsole.Input.ReadBuffer(B, N);
  Write('stream');
  for var X in B do
    Write(' ', X);
  WriteLn;
end;

procedure State;
begin
  WriteLn('Eoln ', Eoln, ', Eof ', Eof);
end;

var
  S: string;
  U: UTF8String;
  C: Char;
  N, M: Integer;
begin
  // Whole lines: ASCII (short, longer than what is kept in place, empty), not ASCII, invalid
  for var I := 1 to 6 do
  begin
    ReadLn(S);
    Show(S);
  end;
  ReadLn(U);
  WriteLn(Length(U), ' ', U);

  // Lines dropped unread, of both kinds, also after Eof and Eoln looked at them
  ReadLn;
  ReadLn;
  State;
  ReadLn;
  State;
  ReadLn;

  // A character, a number and the rest of a line of each kind
  for var I := 1 to 2 do
  begin
    Read(C, N);
    State;
    WriteLn(Ord(C), ' ', N);
    Read(S);
    Show(S);
    State;
    Read(C);
    WriteLn(Ord(C));
  end;

  // Numbers across an ASCII line, a blank one and one that ends with other characters
  Read(N, M);
  WriteLn(N, ' ', M);
  ReadLn(S);
  Show(S);

  // The stream after a part of an ASCII line, and after a whole one (its line break is left)
  Read(C);
  Stream(2);
  Read(S);
  Show(S);
  State;
  Stream(2);

  // The same in a line that is not ASCII: the stream goes on after the character read
  Read(C);
  WriteLn(Ord(C));
  Stream(3);
  Read(S);
  Show(S);
  State;
  Stream(2);

  // The stream before anything is read from a line of each kind that Eof looked at
  State;
  Stream(3);
  ReadLn(S);
  Show(S);
  State;
  Stream(3);
  ReadLn(S);
  Show(S);

  // The whole of a line that is not ASCII with Read: at its end, the line break is left for
  // Read of a character, and for the stream
  Read(S);
  Show(S);
  State;
  Read(S);
  Show(S);
  Read(C);
  WriteLn(Ord(C));
  Read(S);
  Show(S);
  Stream(2);

  // Trailing blanks in the last line, which has no line break
  Read(N);
  State;
  Read(S);
  Show(S);
  State;
  ReadLn(S);
  Show(S);
end.
