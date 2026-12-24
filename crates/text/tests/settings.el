;; Print, for each document, the lines of the keyword elements at the top of
;; its first section, past any comments and its property drawer: the lines
;; from each keyword's first affiliated keyword to the keyword itself.
;; Usage: emacs -Q --batch -l settings.el IN OUT ORG-LISP-DIR ORG-VERSION.
(let* ((args command-line-args-left)
       (in (pop args))
       (out (pop args))
       (lisp (pop args))
       (pin (pop args))
       (coding-system-for-read 'utf-8-unix)
       (coding-system-for-write 'utf-8-unix))
  (setq command-line-args-left nil)
  (add-to-list 'load-path lisp)
  (require 'org)
  (require 'org-element)
  (unless (equal (org-version) pin)
    (error "Org %s loaded from %s; the tests pin Org %s" (org-version) lisp pin))
  (let ((docs (with-temp-buffer
                (insert-file-contents in)
                (split-string (buffer-string) "\0"))))
    (with-temp-file out
      (insert (org-version))
      (dolist (doc docs)
        (insert "\0")
        (insert
         (with-temp-buffer
           (insert doc)
           (org-mode)
           (let* ((tree (org-element-parse-buffer))
                  (first (car (org-element-contents tree)))
                  (kids (and (eq (org-element-type first) 'section)
                             (org-element-contents first)))
                  lines)
             (while (memq (org-element-type (car kids)) '(comment property-drawer))
               (pop kids))
             (while (memq (org-element-type (car kids)) '(comment keyword))
               (let* ((e (pop kids))
                      (from (line-number-at-pos (org-element-property :begin e)))
                      (to (line-number-at-pos (org-element-property :post-affiliated e))))
                 (when (eq (org-element-type e) 'keyword)
                   (dotimes (k (1+ (- to from)))
                     (push (number-to-string (+ from k)) lines)))))
             (string-join (nreverse lines) " "))))))))
