// Extracts the resourcestrings and the TrN calls of a program and the units it uses, in the
// order of the unit names and of the source, into the template.
program Notes;

uses System.SysUtils, Puy.Translations, App.Strings;

const
  Prefix = 'Note: ';

resourcestring
  (* The greeting. *)
  SHello = 'Hello, ' + '%s!';
  SPrefixed = Prefix + 'ready';
  // Not extracted: an empty text is never looked up
  SNothing = '';

  SBye = 'Goodbye.';

procedure Report(Count: Integer);
begin
  // How many notes were removed.
  WriteLn(Format(TrN('%d note was removed.', '%d notes were removed.', Count), [Count]));
  WriteLn(TrN('Menu', 'item', 'items', Count)); // not taken: the comment is after the call
end;

begin
  WriteLn(STitle, SSaved, SHello, SPrefixed, SNothing, SBye);
  // Another place of the same text
  WriteLn(TrN('%d note was removed.', '%d notes were removed.', 2));
  WriteLn(TrN('%d note was removed.', '%d notes are gone.', 2));
  WriteLn(TrN('100%% done', '100%% done', 2));
  Report(1);
end.
