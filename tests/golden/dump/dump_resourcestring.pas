program DumpResourceString;

// The `hir` dump of `resourcestring` (semantics.md 3.6, 9): a use is a read at run time
// (`resstr` with the full name and the original text), also for a one-character value, so
// `Length` of one is not folded; a value built from a constant expression is folded into the
// original text. An empty one is not looked up (the empty `msgid` is the header of a
// translation file): it is the empty string, and not in the resource string section.

const
  Prefix = 'Error: ';

resourcestring
  SFailed = Prefix + 'failed';
  SColon = ':';
  SEmpty = '';

var
  S: string;
begin
  S := SColon;
  WriteLn(SFailed, S, Length(SColon), SEmpty);
end.
