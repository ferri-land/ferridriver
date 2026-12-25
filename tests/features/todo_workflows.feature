Feature: Saved task workflows
  Task changes should survive reopening the app without changing unrelated tasks.

  Scenario: Complete, filter and reopen a task list
    Given my task list contains:
      | Review gate results |
      | Add browser coverage |
    When I check the checkbox in the first list item
    And I reload the page
    Then the task list shows in order:
      | Review gate results |
      | Add browser coverage |
    And the checkbox in the "Review gate results" list item should be checked
    And the task list has 1 remaining tasks
    When I click the "Active" link
    Then the task list shows in order:
      | Add browser coverage |
    When I click the "Completed" link
    Then the task list shows in order:
      | Review gate results |
    When I click the "Clear completed" button
    And I click the "All" link
    And I reload the page
    Then the task list shows in order:
      | Add browser coverage |
    And the task list has 1 remaining tasks

  Scenario: Save an edit and cancel a later edit without losing the saved title
    Given my task list contains:
      | Review gate results |
      | Add browser coverage |
    When I double-click the element "label" in the first list item
    And I fill the element ".edit" in the first list item with "Review Firefox results"
    And I press "Enter"
    And I reload the page
    Then the task list shows in order:
      | Review Firefox results |
      | Add browser coverage   |
    When I double-click the element "label" in the first list item
    And I fill the element ".edit" in the first list item with "Discard this draft"
    And I press "Escape"
    And I reload the page
    Then the task list shows in order:
      | Review Firefox results |
      | Add browser coverage   |
    And the task list has 2 remaining tasks

  Scenario: Completing one duplicate title does not complete or delete the other
    Given my task list contains:
      | Review gate results |
      | Review gate results |
    When I check the checkbox in the first list item
    And I click the "Clear completed" button
    And I reload the page
    Then the task list shows in order:
      | Review gate results |
    And the task list has 1 remaining tasks
    And the checkbox in the element ".todo-list" should not be checked
