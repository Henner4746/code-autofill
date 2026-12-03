// Locale switch for the store mockups: ?lang=de shows .de elements, otherwise .en.
(function () {
  var lang = new URLSearchParams(location.search).get('lang') === 'de' ? 'de' : 'en';
  document.documentElement.lang = lang;
  if (lang === 'de') document.documentElement.classList.add('lang-de');
})();
