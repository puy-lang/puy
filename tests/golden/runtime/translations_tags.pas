program TranslationsTags;

// How a language tag finds its translation (Puy.Translations README 5): the tag itself, then
// without its last subtag, one at a time; '_' is '-' and case does not matter. A tag nothing is
// registered for is not an error: the original texts are read. Registering a tag again replaces
// the translation in its place among Languages; the replacement is used from the next time the
// language is chosen. Negotiate takes the items of an Accept-Language header by quality (in the
// order written for the same quality), skips the items it cannot read and those of quality 0,
// and returns the registered tag of the first one found, or Fallback.

uses
  System.SysUtils, Puy.Translations;

resourcestring
  SColor = 'Color';

function Po(const Text: string): string;
begin
  Result := 'msgctxt "TranslationsTags.SColor"'#10'msgid "Color"'#10'msgstr "' + Text + '"'#10;
end;

procedure Choose(const Tag: string);
begin
  TTranslations.DefaultLanguage := Tag;
  WriteLn(Tag, ' -> ', SColor, ' (available: ', TTranslations.IsAvailable(Tag), ')');
end;

procedure Negotiate(const Header: string);
begin
  WriteLn('"', Header, '" -> "', TTranslations.Negotiate(Header, 'none'), '"');
end;

begin
  TTranslations.LoadText('zh', Po('颜色'));
  TTranslations.LoadText('zh-Hant', Po('顏色'));
  TTranslations.LoadText('en_GB', Po('Colour'));
  TTranslations.LoadText('pt-BR', Po('Cor'));
  WriteLn(string.Join(',', TTranslations.Languages));
  Choose('zh-Hant-TW');
  Choose('ZH_hant');
  Choose('zh-Hans-CN');
  Choose('en-gb');
  Choose('en');
  Choose('pt');
  Choose('');

  TTranslations.DefaultLanguage := 'pt-BR';
  TTranslations.LoadText('PT_br', Po('Cor (2)'));
  WriteLn(string.Join(',', TTranslations.Languages), ': ', SColor);
  TTranslations.DefaultLanguage := 'pt-BR';
  WriteLn(SColor, ' [', TTranslations.DefaultLanguage, ']');

  Negotiate('');
  Negotiate('de');
  Negotiate('de, zh-Hant-TW;q=0.5, en-GB;q=0.8');
  Negotiate('en-US, en-GB');
  Negotiate('zh;q=0.5, pt-br;q=0.5');
  Negotiate(' zh-TW ; q=0.9 , *;q=1, pt;q=1');
  Negotiate('zh;q=0, en-GB;q=0.001');
  Negotiate('zh;q=2, zh;q=x, zh;q=0.1234, zh;q=, zh;Q=1.0, en-GB');
  Negotiate('a b, zh-Hant');
end.
