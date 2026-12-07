const formReg = document.getElementById("register-form");
const formLog = document.getElementById("login-form");
//Cia registracijai
if (formReg) {
    formReg.addEventListener("submit", async (e) => {
        e.preventDefault();

        try {
            const response = await fetch(formReg.action, {
                method: "POST",
                headers: {
                    "Content-Type": "application/x-www-form-urlencoded"
                },
                body: new URLSearchParams(new FormData(formReg))
            });

            if (!response.ok) {
                const message = await response.text();
                showNotification(message, "error");
                return;
            }

            showNotification("Registration successful!", "success");

            setTimeout(() => {
                window.location.href = "/login";
            }, 1500);

        } catch (error) {
            showNotification("Woopsie kazkas susipiso", "error");
            console.error(error);
        }
    });
}
//Cia loginui
if (formLog) {
    formLog.addEventListener("submit", async (e) => {
        e.preventDefault();

        try {
            const response = await fetch(formLog.action, {
                method: "POST",
                headers: {
                    "Content-Type": "application/x-www-form-urlencoded"
                },
                body: new URLSearchParams(new FormData(formLog))
            });

            if (!response.ok) {
                const message = await response.text();
                showNotification(message, "error");
                return;
            }

            showNotification("Login successful!", "success");

            setTimeout(() => {
                window.location.href = "/";
            }, 1500);

        } catch (error) {
            showNotification("Woopsie kazkas susipiso", "error");
            console.error(error);
        }
    });
}
//Cia tsg notifikacija
//amelija ar cia tu??
function showNotification(message, type) {
    let notification = document.getElementById("notification");

    if (!notification) {
        notification = document.createElement("div");
        notification.id = "notification";
        notification.setAttribute("role", "status");
        notification.setAttribute("aria-live", "polite");
        document.body.appendChild(notification);
    }

    notification.textContent = message;
    notification.className = `notification ${type} show`;

    setTimeout(() => {
        notification.classList.remove("show");
    }, 3000);
}

const textarea = document.querySelector(".textbox");
const current = document.getElementById("current");

if (textarea && current) {
    textarea.addEventListener("input", () => {
        const characterCount = textarea.value.length;
        current.textContent = characterCount;
    });
}

const avatarOptions = document.querySelectorAll(".avatar-option");
const profileAvatar = document.getElementById("profile-avatar");
const avatarDropdown = document.querySelector(".avatar-dropdown");
const avatarStatus = document.getElementById("avatar-status");

if (profileAvatar && avatarDropdown && avatarStatus) {
    avatarOptions.forEach(option => {
        option.addEventListener("click", async () => {
            const avatar = option.dataset.avatar;

            avatarOptions.forEach(btn => btn.disabled = true);
            avatarStatus.textContent = "";

            try {
                const csrf_token = document.querySelector(".avatar-menu")?.dataset.csrf || "";
                const response = await fetch("/avatar", {
                    method: "POST",
                    headers: {
                        "Content-Type": "application/x-www-form-urlencoded"
                    },
                    body: new URLSearchParams({ avatar, csrf_token })
                });

                if (!response.ok) {
                    avatarStatus.textContent = await response.text();
                    return;
                }

                profileAvatar.src = `/res/avatars/pic${avatar}.png`;
                avatarDropdown.open = false;
            } catch (error) {
                avatarStatus.textContent = "Could not update avatar :(";
                console.error(error);
            } finally {
                avatarOptions.forEach(btn => btn.disabled = false);
            }
        });
    });
}

//filtravimui

const filterButtons = document.querySelectorAll(".filter-btn");
const postBoxes = document.querySelectorAll(".posts-feed .post-box");

if (filterButtons.length > 0) {
    filterButtons.forEach(button => {
        button.addEventListener("click", () => {
            filterButtons.forEach(btn => btn.classList.remove("active"));
            button.classList.add("active");

            const selectedTag = button.dataset.filter;

            postBoxes.forEach(post => {
                const postTagEl = post.querySelector(".post-tag");
                const postTag = postTagEl ? postTagEl.textContent.trim() : "";

                if (selectedTag === "all" || postTag === selectedTag) {
                    post.style.display = "";
                } else {
                    post.style.display = "none";
                }
            });
        });
    });
}

const FLASH_MESSAGES = {
    success: {
        username_updated: "Username updated!",
        password_updated: "Password updated!",
        account_deleted: "Account deleted.",
        timeout_set: "User timed out.",
        timeout_cleared: "Timeout removed.",
        user_banned: "User banned.",
        user_unbanned: "User unbanned.",
    },
    error: {
        update_failed: "Could not update username. It may already be taken.",
        invalid_current_password: "Current password is incorrect.",
        password_failed: "Could not update password.",
        delete_failed: "Could not delete account.",
    },
};

(function showFlashFromUrl() {
    const params = new URLSearchParams(window.location.search);

    for (const type of ["success", "error"]) {
        const code = params.get(type);
        if (code && Object.prototype.hasOwnProperty.call(FLASH_MESSAGES[type], code)) {
            showNotification(FLASH_MESSAGES[type][code], type);

            
            params.delete(type);
            const query = params.toString();
            history.replaceState(null, "", window.location.pathname + (query ? "?" + query : ""));
            return;
        }
    }
})();

// Paimam dabartinio puslapio versija ir perkeliam tik balsus/komentarus
async function refreshInline(form) {
    const idInput = form.querySelector('input[name="post_id"], input[name="writeup_id"]');
    if (!idInput) return false;

    const res = await fetch(window.location.href, {
        credentials: "same-origin",
        cache: "no-store"
    });
    if (!res.ok) return false;

    const doc = new DOMParser().parseFromString(await res.text(), "text/html");
    const selector = `form[action="${form.getAttribute("action")}"]` +
        `[class="${form.className}"]`;

    const fresh = Array.from(doc.querySelectorAll(selector)).find(f => {
        const i = f.querySelector(`input[name="${idInput.name}"]`);
        return i && i.value === idInput.value;
    });
    if (!fresh) return false;

    if (form.classList.contains("post-votes")) {
        // mygtukai + skaicius (form lieka tas pats)
        form.innerHTML = fresh.innerHTML;
    } else {
        // komentaru sarasas + skaiciukas, details lieka atidarytas
        const details = form.closest(".comments-details");
        const freshDetails = fresh.closest(".comments-details");
        if (!details || !freshDetails) return false;

        details.querySelector(".comments-list").innerHTML =
            freshDetails.querySelector(".comments-list").innerHTML;
        details.querySelector(".comments-toggle").innerHTML =
            freshDetails.querySelector(".comments-toggle").innerHTML;
    }
    return true;
}

document.querySelectorAll('form[method="POST" i]').forEach(form => {
    if (form.id === "login-form" || form.id === "register-form") return;

    form.addEventListener("submit", async (e) => {
        e.preventDefault();

        const submitter = e.submitter;
        const body = new URLSearchParams(new FormData(form, submitter));
        if (submitter) submitter.disabled = true;

        try {
            const response = await fetch(form.action, {
                method: "POST",
                headers: { "Content-Type": "application/x-www-form-urlencoded" },
                body
            });

            if (!response.ok) {
                const message = await response.text();
                showNotification(message || `Something went wrong (${response.status}).`, "error");
                return;
            }

            const isInline = form.matches(".post-votes, .comment-form");

            // atnaujina tik reikiamas vietas o ne refreshina page
            if (isInline) {
                // sveciui serveris permeta i /login, tada einam ten
                if (response.redirected && new URL(response.url).pathname === "/login") {
                    window.location.href = response.url;
                    return;
                }

                if (await refreshInline(form)) {
                    if (form.classList.contains("comment-form")) form.reset();
                    return;
                }
                // jei nepavyko atnaujinti, griztam prie seno elgesio
            }

            if (response.redirected) {
                window.location.href = response.url;
            } else {
                showNotification(await response.text(), "success");
            }
        } catch (error) {
            showNotification("Could not reach the server.", "error");
            console.error(error);
        } finally {
            if (submitter) submitter.disabled = false;
        }
    });
});

const printBtn = document.getElementById("print-btn");
if (printBtn) {
    printBtn.addEventListener("click", () => window.print());
}

// write-up nuotraukos: iki 3 vnt., ikeliamos is karto, o formos siuntimo metu
// i serveri nueina tik ju vardai (image1, image2, image3)
const MAX_IMAGES = 3;
const imageInput = document.getElementById("image-upload");
const imageStatus = document.getElementById("image-upload-status");
const imageList = document.getElementById("image-list");

if (imageInput && imageList) {
    const form = imageInput.closest("form");
    const nameOk = (n) => /^[0-9a-f]{32}\.(png|jpg|gif|webp)$/.test(n);
    let images = (imageList.dataset.existing || "").split(",").filter(nameOk);

    function renderImages() {
        imageList.replaceChildren();

        images.forEach((name, index) => {
            const li = document.createElement("li");
            li.className = "image-list-item";

            const img = document.createElement("img");
            img.src = `/uploads/${name}`;
            img.alt = `Image ${index + 1}`;

            const remove = document.createElement("button");
            remove.type = "button";
            remove.className = "btn btn-danger";
            remove.textContent = "Remove";
            remove.setAttribute("aria-label", `Remove image ${index + 1}`);
            remove.addEventListener("click", () => {
                images = images.filter(n => n !== name);
                renderImages();
            });

            // slepiamas laukas, kuri skaito serveris
            const hidden = document.createElement("input");
            hidden.type = "hidden";
            hidden.name = `image${index + 1}`;
            hidden.value = name;

            li.append(img, remove, hidden);
            imageList.appendChild(li);
        });

        imageInput.disabled = images.length >= MAX_IMAGES;
        imageStatus.textContent = images.length >= MAX_IMAGES
            ? "Maximum of 3 images reached."
            : `${images.length}/${MAX_IMAGES} images`;
    }

    imageInput.addEventListener("change", async () => {
        const files = Array.from(imageInput.files).slice(0, MAX_IMAGES - images.length);
        const csrf = form.querySelector('input[name="csrf_token"]')?.value || "";
        imageInput.disabled = true;

        for (const file of files) {
            imageStatus.textContent = `Uploading ${file.name}...`;
            try {
                const response = await fetch("/upload", {
                    method: "POST",
                    headers: { "X-CSRF-Token": csrf },
                    body: file
                });
                const text = await response.text();

                if (!response.ok) {
                    showNotification(text || `Upload failed (${response.status}).`, "error");
                    break;
                }

                const name = text.replace("/uploads/", "");
                if (!nameOk(name)) {
                    showNotification("Unexpected server response.", "error");
                    break;
                }
                images.push(name);
            } catch (error) {
                showNotification("Could not upload the image.", "error");
                console.error(error);
                break;
            }
        }

        imageInput.value = "";
        renderImages();
    });

    renderImages();
}