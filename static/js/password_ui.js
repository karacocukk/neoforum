(function () {
  document.querySelectorAll("[data-pw-toggle]").forEach(function (btn) {
    btn.addEventListener("click", function () {
      var wrap = btn.closest(".password-field-wrap");
      if (!wrap) return;
      var input = wrap.querySelector("input");
      if (!input) return;
      var showing = input.type === "text";
      input.type = showing ? "password" : "text";
      btn.classList.toggle("is-visible", !showing);
      btn.setAttribute("aria-pressed", showing ? "false" : "true");
      var label = showing ? btn.dataset.showLabel : btn.dataset.hideLabel;
      if (label) {
        btn.setAttribute("aria-label", label);
        btn.setAttribute("title", label);
      }
    });
  });

  function scorePassword(pw) {
    if (!pw) return 0;
    var classes = 0;
    if (/[a-z]/.test(pw)) classes++;
    if (/[A-Z]/.test(pw)) classes++;
    if (/[0-9]/.test(pw)) classes++;
    if (/[^a-zA-Z0-9]/.test(pw)) classes++;
    if (pw.length < 8) return 1;
    if (pw.length < 12) return classes >= 3 ? 2 : 1;
    if (pw.length >= 16 && classes >= 3) return 4;
    if (classes >= 3) return 4;
    if (classes >= 2) return 3;
    return 2;
  }

  document.querySelectorAll("[data-pw-strength]").forEach(function (meter) {
    var form = meter.closest("form");
    if (!form) return;
    var pwInput = form.querySelector('input[name="password"], input[name="new_password"]');
    var confirmInput = form.querySelector('input[name="password_confirm"], input[name="confirm_password"]');
    var labelEl = meter.querySelector("[data-pw-strength-label]");
    var matchEl = form.querySelector("[data-pw-match]");
    if (!pwInput) return;

    var labels = [
      "",
      meter.dataset.weak || "Weak",
      meter.dataset.fair || "Fair",
      meter.dataset.good || "Good",
      meter.dataset.strong || "Strong",
    ];

    function update() {
      var val = pwInput.value || "";
      meter.hidden = val.length === 0;
      var level = scorePassword(val);
      meter.dataset.level = String(level);
      if (labelEl) labelEl.textContent = labels[level] || "";

      if (matchEl && confirmInput) {
        var cval = confirmInput.value || "";
        if (!cval) {
          matchEl.textContent = "";
          matchEl.dataset.state = "";
        } else if (val === cval) {
          matchEl.textContent = matchEl.dataset.ok || "Match";
          matchEl.dataset.state = "ok";
        } else {
          matchEl.textContent = matchEl.dataset.no || "No match";
          matchEl.dataset.state = "no";
        }
      }
    }

    pwInput.addEventListener("input", update);
    pwInput.addEventListener("change", update);
    if (confirmInput) {
      confirmInput.addEventListener("input", update);
      confirmInput.addEventListener("change", update);
    }
    update();
  });
})();
