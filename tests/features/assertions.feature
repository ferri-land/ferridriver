Feature: What is on the page

  Background:
    Given I am on "/forms.html"

  Scenario: Text and elements
    Then I should see "Registration Form"
    And I should see the "Registration Form" heading
    And I should see "Register" in the element "form"
    But I should not see "Sign in"
    And I should not see the "Sign in" button

  Scenario: Several at once
    Then I should see:
      | Full Name  |
      | Email      |
      | Newsletter |
    And I should see 3 radio buttons
    And I should see 2 checkboxes in the element "form"

  Scenario: The state of an element
    Then the "Full Name" field should be required
    And the "Full Name" field should be empty
    And the "Phone" field should not be required
    And the "Register" button should be enabled
    And the "Email" radio button should be checked
    And the "Phone" radio button should not be checked

  Scenario: Choices of a dropdown
    Then the "Country" dropdown should have these options:
      | Select country |
      | United States  |
      | United Kingdom |
      | Germany        |
      | France         |
      | Japan          |

  Scenario: The page itself
    Then I should be on "/forms.html"
    And I should not be on "/login"
    And the page title should be "Forms test"
    And the page title should contain "Forms"
