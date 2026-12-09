(function () {
  var token = window.location.hash.slice(1);
  var field = document.querySelector("[data-auth-token]");
  if (field && /^[A-Za-z0-9]{64}$/.test(token)) {
    field.value = token;
  }
  if (window.location.hash) {
    window.history.replaceState(null, "", window.location.pathname + window.location.search);
  }
})();
